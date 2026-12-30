//! The declarations needed by TypeScript imports and package views. Data
//! imports retain their module rows for admission (LLP 1133 D6 rule 1);
//! a view's rows are retained only if the expanded root places that view.
//! The TypeScript walk matches the bake's `usedPackages`
//! (`js/bake/src/typescript.mjs`).

use super::{
    uses::{contract_only, streams},
    Loader, Package,
};
#[cfg(feature = "ts-imports")]
use crate::resolve::lexical;
use crate::resolve::{resolve_view_in, resolve_within_in, Origin, Resolved};
use contract_syntax::Span;
#[cfg(feature = "ts-imports")]
use oxc_ast::ast::{
    BindingPattern, ExportAllDeclaration, ExportFromDeclaration, Expression, ImportDeclaration,
    ImportDeclarationSpecifier, ImportExpression,
};
#[cfg(feature = "ts-imports")]
use oxc_ast::AstKind;
#[cfg(feature = "ts-imports")]
use oxc_ast_visit::{walk, Visit};
#[cfg(feature = "ts-imports")]
use oxc_semantic::{Semantic, SemanticBuilder};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

impl Loader<'_, '_> {
    /// Reserve data calls before implicit module declarations take their names.
    pub(super) fn data_sources_from(
        &self,
        summaries: &[contract_syntax::scope::FileRefSummary],
    ) -> BTreeSet<String> {
        summaries
            .iter()
            .enumerate()
            .flat_map(|(index, summary)| {
                summary
                    .sources
                    .iter()
                    .filter(move |name| !self.names_module(index, name))
                    .cloned()
            })
            .collect()
    }

    /// The names Contract asks `app.ts` to export.
    #[cfg_attr(not(feature = "ts-imports"), allow(dead_code))]
    fn data_calls(&self) -> BTreeSet<String> {
        let summaries: Vec<_> = self
            .units
            .iter()
            .map(|unit| contract_syntax::scope::summary(&unit.file))
            .collect();
        self.data_sources_from(&summaries)
    }

    pub(super) fn names_module(&self, index: usize, name: &str) -> bool {
        let unit = &self.units[index];
        unit.file.modules.iter().any(|m| m.name == name)
            || unit
                .file
                .uses
                .iter()
                .zip(&unit.targets)
                .any(|(u, &target)| {
                    u.names
                        .iter()
                        .any(|n| n.local() == name && self.names_module(target, &n.name))
                })
    }

    /// Load the declaration of each package `app.ts` reaches an import of,
    /// and mark the names imported by the primary data module.
    pub(super) fn load_data_packages(
        &mut self,
        module: &Path,
        target: Option<&str>,
        manifest: Option<&crate::Manifest>,
    ) -> Result<(), Vec<crate::CompileError>> {
        let directory = module.parent().unwrap_or(self.app_root);
        let mut grants = self.sources.fetch_grants.take();
        let names = imported(
            module,
            directory,
            &mut grants,
            target,
            self,
            manifest.or(self.sources.manifest.as_ref()),
        );
        self.sources.fetch_grants = grants;
        let names = names?;
        if let Some(error) = target.and_then(|host| refused_on(host, &names)) {
            return Err(vec![error]);
        }
        self.load_packages(names, target)
    }

    /// LLP 1172.014 E7. Resolve these roots before name allocation so
    /// multiple packages can expose the same operation in an update.
    pub(super) fn link_locals(
        &mut self,
        manifest: &crate::Manifest,
    ) -> Result<(), Vec<crate::CompileError>> {
        self.sources
            .linked_locals
            .extend(manifest.linked_locals().map(str::to_owned));
        let roots = self
            .sources
            .linked_locals
            .iter()
            .map(|id| {
                (
                    (self.app_root.to_owned(), id.clone()),
                    ImportedNames {
                        all: true,
                        ..Default::default()
                    },
                )
            })
            .collect();
        self.load_packages(roots, None)
    }

    pub(super) fn load_implicit_packages(&mut self) -> Result<(), Vec<crate::CompileError>> {
        if self.sources.manifest.is_none() {
            let mut clipboard = false;
            if self
                .root_given
                .file_name()
                .is_some_and(|name| name == "app.contract")
            {
                if let Ok((manifest, bytes)) =
                    crate::Manifest::read_with_source_in(self.app_root, self.cx.policy.as_mut())
                {
                    self.link_locals(&manifest)?;
                    clipboard = crate::preflight::lists_package(&manifest, "@exact/clipboard");
                    self.sources.manifest = Some(manifest);
                    self.sources.manifest_bytes = bytes;
                }
                if let Some(module) = ts_file(&self.app_root.join("app")) {
                    self.load_data_packages(&module, None, None)?;
                }
            }
            let tags = self
                .units
                .iter()
                .flat_map(|u| contract_lower::module_tags(&u.file))
                .map(|(tag, _)| tag)
                .collect();
            self.load_view_packages(&tags)?;
            if clipboard {
                self.load_implicit_clipboard()?;
            }
        }
        Ok(())
    }

    pub(super) fn load_view_packages(
        &mut self,
        tags: &BTreeSet<String>,
    ) -> Result<(), Vec<crate::CompileError>> {
        if tags.is_empty()
            && !self
                .units
                .iter()
                .any(|unit| !contract_lower::module_tags(&unit.file).is_empty())
        {
            return Ok(());
        }
        let app = self.app_root;
        let bounded = self.declaration_files.boundary.is_some();
        let deps = crate::package_views::own_dependencies(app, self.cx.policy.as_mut(), bounded);
        if deps.is_empty() {
            return Ok(());
        }
        let mut selected = BTreeMap::new();
        let views = crate::package_views::declared_with(deps, |name| {
            let mut consulted = Vec::new();
            let resolved =
                resolve_view_in(self.cx.policy.as_mut(), name, app, &mut consulted, bounded);
            // Keep watch sentinels inside the app so installing a declared
            // dependency invalidates, while dropping manifests of unadmitted
            // non-Exact packages hoisted outside the app directory.
            let keep_in_app = |consulted: Vec<PathBuf>, out: &mut Vec<PathBuf>| {
                out.extend(consulted.into_iter().filter(|p| p.starts_with(app)));
            };
            let Ok(resolved) = resolved else {
                keep_in_app(consulted, &mut self.sources.consulted);
                return None;
            };
            let Origin::Package { root, .. } = &resolved.origin else {
                keep_in_app(consulted, &mut self.sources.consulted);
                return None;
            };
            if resolved.key.file_name() != Some(std::ffi::OsStr::new("exact.json")) {
                keep_in_app(consulted, &mut self.sources.consulted);
                return None;
            }
            let Ok(text) = self.declaration_files.read(&resolved, app) else {
                keep_in_app(consulted, &mut self.sources.consulted);
                return None;
            };
            let Ok(json) = serde_json::from_str(&text) else {
                keep_in_app(consulted, &mut self.sources.consulted);
                return None;
            };
            let declaration = (root.clone(), json);
            self.sources.consulted.extend(consulted);
            selected.insert(name.to_owned(), resolved);
            Some(declaration)
        });
        for (tag, view) in
            views.map_err(|e| vec![super::name_error(e.id, e.message, Span::default())])?
        {
            if let Some(prior) = self.sources.views.get(&tag) {
                return Err(vec![super::name_error(
                    "bake-view-twice",
                    format!(
                        "`{tag}` is declared by {} and {}",
                        prior.package, view.package
                    ),
                    Span::default(),
                )]);
            }
            self.sources.views.insert(tag, view);
        }
        let packages: BTreeSet<_> = self
            .sources
            .views
            .values()
            .filter(|view| tags.contains(&view.tag))
            .map(|view| view.package.clone())
            .collect();
        let mut selected_any = false;
        for name in packages {
            let Some(resolved) = selected.remove(&name) else {
                continue;
            };
            selected_any = true;
            let depth = self.active.len();
            let linked = if self
                .sources
                .origins
                .iter()
                .any(|origin| matches!(origin, Origin::Pinned(pkg) if pkg == &name))
            {
                Err(vec![super::name_error(
                    "contract-use-declaration",
                    format!("`{name}` selects both a pinned module and a view interface; use a single workspace declaration for the operations and view."),
                    Span::default(),
                )])
            } else {
                let step = crate::module_targets::PackageStep::view(&name);
                self.load_package(resolved, &name, None, step, None)
            };
            self.kept(depth, linked)?;
        }
        if selected_any {
            let manifest = app.join("package.json");
            if !self.sources.consulted.contains(&manifest) {
                self.sources.consulted.push(manifest);
            }
        }
        Ok(())
    }

    /// Each bare specifier resolves from the directory of the file importing it.
    fn load_packages(
        &mut self,
        names: BTreeMap<(PathBuf, String), ImportedNames>,
        target: Option<&str>,
    ) -> Result<(), Vec<crate::CompileError>> {
        let app_root = self.app_root;
        for ((directory, name), imported) in names {
            let depth = self.active.len();
            let mut consulted = Vec::new();
            let resolved = match resolve_within_in(
                self.cx.policy.as_mut(),
                &name,
                &directory,
                &Origin::App,
                app_root,
                &mut consulted,
                self.declaration_files.boundary.is_some(),
            ) {
                Ok(resolved) => resolved,
                Err((id, message))
                    if name.starts_with("local/")
                        || matches!(
                            id,
                            "contract-use-standard-unavailable" | "contract-use-package-outside"
                        ) =>
                {
                    self.kept(
                        depth,
                        Err(vec![imported.locate(
                            "",
                            super::name_error(id, message, Span::default()),
                        )]),
                    )?;
                    continue;
                }
                // A package the importer's own manifest does not declare is
                // refused when an installation beyond it is an Exact
                // declaration; any other module is TypeScript's alone.
                Err((id @ "contract-use-package", message))
                    if resolve_within_in(
                        self.cx.policy.as_mut(),
                        &name,
                        &directory,
                        &Origin::App,
                        app_root,
                        &mut Vec::new(),
                        false,
                    )
                    .is_ok_and(|beyond| beyond.key.file_name() == Some("exact.json".as_ref())) =>
                {
                    self.kept(
                        depth,
                        Err(vec![imported.locate(
                            "",
                            super::name_error(id, message, Span::default()),
                        )]),
                    )?;
                    continue;
                }
                Err(_) => continue,
            };
            self.sources.consulted.extend(consulted);
            let within = crate::module_targets::relative_source_root(app_root, &directory)
                .map(|within| crate::module_targets::portable_path(&within))
                .unwrap_or_default();
            let step = crate::module_targets::PackageStep::data(&name, within);
            let linked = self.load_package(resolved, &name, Some(&imported), step, target);
            self.kept(depth, linked)?;
        }
        Ok(())
    }

    fn load_package(
        &mut self,
        resolved: Resolved,
        name: &str,
        imported: Option<&ImportedNames>,
        step: crate::module_targets::PackageStep,
        target: Option<&str>,
    ) -> Result<(), Vec<crate::CompileError>> {
        let span = Span::at(1, 0, 0, 0);
        match &resolved.origin {
            Origin::Pinned(_) if imported.is_some() => (),
            Origin::Package {
                version,
                root,
                manifest,
                ..
            } if resolved.key.file_name().is_some_and(|f| f == "exact.json") => {
                let package = Package {
                    name: name.to_owned(),
                    version: version.clone(),
                    root: root.clone(),
                    manifest: manifest.clone(),
                };
                if !self.sources.packages.contains(&package) {
                    self.sources.packages.push(package);
                }
            }
            _ => return Ok(()),
        }
        let described = if self.sources.linked_locals.contains(name) {
            format!("`{name}`, which app.json links ahead of use")
        } else if imported.is_some() {
            format!("`{name}`, which the app's data code imports")
        } else {
            format!("`{name}`, which serves a view the app places")
        };
        let view = imported.is_none();
        let view_only = view && !self.cache.contains_key(&resolved.key);
        let locate = |operation: &str, error| match imported {
            Some(bindings) => bindings.locate(operation, error),
            None => error,
        };
        let unit = self
            .load_resolved(resolved, step, &described, span)
            .map_err(|errors| {
                errors
                    .into_iter()
                    .map(|error| {
                        if error.file.is_none() && error.span == span {
                            locate("", error)
                        } else {
                            error
                        }
                    })
                    .collect::<Vec<_>>()
            })?;
        // An imported group reaches each member it names.
        let declaration = imported.map(|_| {
            serde_json::from_str::<serde_json::Value>(&self.sources.texts[unit]).unwrap_or_default()
        });
        let names: BTreeSet<String> = imported
            .into_iter()
            .flat_map(|bindings| &bindings.names)
            .flat_map(|name| {
                let members = declaration
                    .as_ref()
                    .map(|declaration| crate::declaration::group_members(declaration, name));
                std::iter::once(name.clone()).chain(members.into_iter().flatten())
            })
            .collect();
        let file = &self.units[unit].file;
        if name.starts_with("local/") {
            if let Some(missing) = imported
                .into_iter()
                .flat_map(|bindings| &bindings.types)
                .find(|n| !file.shapes.iter().any(|s| s.name == **n))
            {
                return Err(vec![locate(
                    missing,
                    super::name_error(
                        "contract-use-unknown",
                        format!("{described}, exports no type named `{missing}`"),
                        span,
                    ),
                )]);
            }
            let modules = &file.modules;
            if let Some(missing) = names
                .iter()
                .find(|n| !modules.iter().any(|m| m.declared == **n))
            {
                return Err(vec![locate(
                    missing,
                    super::name_error(
                        "contract-use-unknown",
                        format!("{described}, exports no value named `{missing}`"),
                        span,
                    ),
                )]);
            }
        }
        // Without a target the build of each host decides.
        let reads = matches!(target, None | Some("linux" | "windows"));
        let contract_only =
            |m: &contract_syntax::ModuleDecl| contract_only(m).filter(|_| !(reads && streams(m)));
        let members = imported.into_iter().flat_map(|bindings| &bindings.members);
        if let Some(member) = names.iter().chain(members).find(|n| {
            file.modules
                .iter()
                .any(|m| m.declared == **n && contract_only(m).is_some())
        }) {
            let stream = file
                .modules
                .iter()
                .any(|m| m.declared == *member && streams(m));
            let more = if stream {
                ", and read this stream only on Linux and Windows"
            } else {
                ""
            };
            return Err(vec![locate(member, super::name_error(
                "contract-module-kind",
                format!("Use `{member}` from `{name}` as a Contract resource. TypeScript can call only `async` operations{more}."),
                span,
            ))]);
        }
        // A press reaches a Contract call. It is spent before TypeScript runs.
        let presses: BTreeSet<&str> = declaration
            .iter()
            .flat_map(|d| d["operations"].as_array())
            .flatten()
            .filter(|op| op["activation"] == true)
            .filter_map(|op| op["name"].as_str())
            .collect();
        let read = |op: &str| imported.is_some_and(|b| b.reads(op)) || names.contains(op);
        if let Some(op) = presses.iter().find(|op| read(op)) {
            return Err(vec![locate(op, needs_press(op, name, "", span))]);
        }
        let all = imported.is_some_and(|bindings| bindings.all);
        // Some host refuses these calls, so a whole-module import brings in only those it reads.
        let unread: BTreeSet<&str> = (declaration.iter())
            .flat_map(|d| {
                let operations = d["operations"].as_array().into_iter().flatten();
                operations.filter(|op| {
                    let slice = op["slice"].as_str().unwrap_or_default();
                    !d["slices"][slice]["targetRefusals"].is_null()
                })
            })
            .filter_map(|op| op["name"].as_str())
            .filter(|op| {
                let group = op.split_once('.').map_or(*op, |(group, _)| group);
                ![WHOLE, group, *op].into_iter().any(read)
            })
            .collect();
        let linked = self.sources.linked_locals.contains(name);
        for module in &mut self.units[unit].file.modules {
            if linked || !name.starts_with("local/") || !module.declared.contains('.') {
                // A whole-module import brings in only what TypeScript can call.
                let callable = linked
                    || contract_only(module).is_none()
                        && !unread.contains(module.declared.as_str())
                        && !presses.contains(module.declared.as_str());
                module.imported |= all && callable || names.contains(&module.declared);
            }
            module.view_only |= view_only;
        }
        Ok(())
    }
}

fn needs_press(op: &str, package: &str, host: &str, span: Span) -> crate::CompileError {
    super::name_error(
        "contract-ts-press",
        format!("{host}`{op}` from `{package}` must run directly from a press, so TypeScript cannot call it. Remove the import and use `{op}` in an action in Contract."),
        span,
    )
}

/// The refusal of the package `id` on this host, if its TypeScript `reads` an
/// operation that TypeScript can call only on other hosts.
fn refused_operation(
    host: &str,
    id: &str,
    used: &ImportedNames,
    whole: bool,
) -> Option<crate::CompileError> {
    let reads = |name| used.reads(if whole { WHOLE } else { name });
    let locate = |name: &str, error| used.locate(if whole { WHOLE } else { name }, error);
    match id {
        // Contract compiles this statement to a host command, so no
        // provider is linked for TypeScript to call.
        "@exact/clipboard" if host != "web" && reads("writeText") => Some(locate("writeText", super::name_error(
            "contract-module-target-unsupported",
            format!("On {host}, `writeText` from `@exact/clipboard` runs only as a Contract statement. Remove it from the TypeScript import and call it in an action."),
            Span::default(),
        ))),
        // The Apple provider starts from the screen that holds the press.
        "@exact/media" if matches!(host, "ios" | "macos") && reads("startAudioRecording") => {
            let on = format!("On {host}, ");
            Some(locate("startAudioRecording", needs_press("startAudioRecording", id, &on, Span::default())))
        }
        // The Linux worker for app.ts sends no calls to a provider.
        "@exact/notifications" if host == "linux" => {
            let calls = ["scheduleLocal", "cancelLocal", "setAppBadge", "clearAppBadge"];
            let name = calls.into_iter().find(|name| reads(name))?;
            Some(locate(name, super::name_error(
                "contract-module-target-unsupported",
                format!("On {host}, `{name}` from `@exact/notifications` runs only from Contract. Remove it from the TypeScript import and call it in an action."),
                Span::default(),
            )))
        }
        _ => None,
    }
}

fn refused_on(
    host: &str,
    names: &BTreeMap<(PathBuf, String), ImportedNames>,
) -> Option<crate::CompileError> {
    names.iter().find_map(|((_, id), used)| {
        refused_operation(host, id, used, false).or_else(|| {
            let mut error = refused_operation(host, id, used, true)?;
            error.message.push_str(
                " This code uses the whole package as a value. Import the operations it calls by name.",
            );
            Some(error)
        })
    })
}

/// One TypeScript file the data module reaches, kept for the `exact:secrets` checks.
#[cfg(feature = "ts-imports")]
struct Walked {
    file: PathBuf,
    text: String,
    /// The first import of `exact:secrets` itself, also a dynamic one.
    direct: Option<oxc_span::Span>,
    /// Each local import specifier and the file it resolves to.
    local: Vec<(String, PathBuf)>,
}

#[cfg(feature = "ts-imports")]
fn with_program<T>(
    file: &Path,
    text: &str,
    inspect: impl for<'a> FnOnce(&'a oxc_ast::ast::Program<'a>) -> T,
) -> T {
    let source =
        oxc_span::SourceType::from_path(file).unwrap_or_else(|_| oxc_span::SourceType::ts());
    let arena = oxc_allocator::Allocator::default();
    let parsed = oxc_parser::Parser::new(&arena, text, source).parse();
    inspect(arena.alloc(parsed.program))
}

/// Check every literal name that reaches `exact:secrets`, directly or through a local
/// module that forwards it, and refuse the import on a host that cannot load it.
#[cfg(feature = "ts-imports")]
fn secret_refusal(
    module: &Path,
    walked: &[Walked],
    lines: &[String],
    reserved: &exact_js_admit::secrets::Reservations,
    host: Option<&str>,
    collection: bool,
) -> Option<crate::CompileError> {
    use exact_js_admit::secrets::{self, Forwarded, Links};
    // `exact:secrets` is module 0, and the file at `i` is module `i + 1`.
    let numbers: BTreeMap<_, _> = (1..)
        .zip(walked)
        .map(|(number, w)| (w.file.as_path(), number))
        .collect();
    let files: Vec<BTreeMap<String, usize>> = walked
        .iter()
        .map(|w| {
            let rows = w.local.iter();
            rows.filter_map(|(spec, file)| Some((spec.clone(), *numbers.get(file.as_path())?)))
                .collect()
        })
        .collect();
    let mut modules = vec![Forwarded::new(); walked.len() + 1];
    modules[0] = secrets::functions();
    let reaches = |i: usize, modules: &[Forwarded]| {
        let mut local = files[i].values();
        walked[i].direct.is_some() || local.any(|&number| !modules[number].is_empty())
    };
    // Each round but the last finds another name that a module forwards.
    let mut changed = true;
    while changed {
        changed = false;
        for (i, w) in walked.iter().enumerate() {
            if !reaches(i, &modules) {
                continue;
            }
            let links = Links {
                files: &files[i],
                modules: &modules,
            };
            let names = with_program(&w.file, &w.text, |p| secrets::forwarded(p, &links));
            for (name, value) in names {
                modules[i + 1].entry(name).or_insert_with(|| {
                    changed = true;
                    value
                });
            }
        }
    }
    let reached = walked.iter().enumerate();
    let reached = reached.filter(|(i, _)| reaches(*i, &modules));
    let calls = reached.flat_map(|(i, w)| {
        let links = Links {
            files: &files[i],
            modules: &modules,
        };
        let calls = with_program(&w.file, &w.text, |p| secrets::calls(p, &links));
        calls.into_iter().map(move |(name, at)| (name, (w, at)))
    });
    let site = walked.iter().find_map(|w| Some((w, w.direct?)))?;
    let refuse = |id, message, (w, at): (&Walked, _)| {
        let mut error = super::name_error(id, message, line_span(&w.text, at));
        error.file = Some(w.file.clone().into());
        error
    };
    let kept = match reserved.admit(lines, site, calls) {
        Ok(kept) => kept,
        Err(refusal) => return Some(refuse(refusal.id, refusal.message, refusal.at)),
    };
    if module.file_name().is_some_and(|name| name != "app.ts") {
        let message = "`exact build` reads only `app.ts`, so it cannot load `exact:secrets` from \
                       this entry. Rename the entry to `app.ts`.";
        return Some(refuse(
            "contract-module-entry-unsupported",
            message.into(),
            site,
        ));
    }
    let host = host?;
    if matches!(host, "ios" | "macos" | "android") {
        let store = secrets::secret_store(host, collection);
        let message = secrets::unapplied_policy(store, &kept)?;
        return Some(refuse("contract-module-target-unsupported", message, site));
    }
    let message = if host == "web" {
        "The web cannot load `exact:secrets`, because every script of a page can read what the page \
         stores. Remove the import. Let your server keep the login in an HttpOnly cookie."
            .into()
    } else {
        format!("{host} cannot load `exact:secrets`. Remove the import from this target's entry.")
    };
    Some(refuse("contract-module-target-unsupported", message, site))
}

/// A diagnostic marks one line, so a range that spans lines ends at the first line's end.
#[cfg(feature = "ts-imports")]
pub(crate) fn line_span(text: &str, at: oxc_span::Span) -> Span {
    let before = &text[..at.start as usize];
    let line = before.matches('\n').count() as u32 + 1;
    let col = before.rsplit('\n').next().unwrap_or_default().len() as u32 + 1;
    let marked = &text[at.start as usize..at.end as usize];
    let width = marked.lines().next().unwrap_or_default().len() as u32;
    Span::at(line, col, col + width, 0)
}

/// The package names TypeScript reached from `app.ts` through relative
/// imports, by importing directory and name. App-owned type imports load
/// the schema so their declarations can be checked without a provider.
#[cfg(feature = "ts-imports")]
fn imported(
    module: &Path,
    app: &Path,
    grants: &mut Option<Box<crate::grants::FetchGrants>>,
    target: Option<&str>,
    loader: &Loader<'_, '_>,
    manifest: Option<&crate::Manifest>,
) -> Result<BTreeMap<(PathBuf, String), ImportedNames>, Vec<crate::CompileError>> {
    use exact_js_admit::secrets::Reservations;
    let mut names = BTreeMap::<_, ImportedNames>::new();
    let mut exports = BTreeMap::new();
    let mut asked = Vec::new();
    let mut seen = BTreeSet::new();
    let mut secret_lines = Vec::new();
    let mut walked = Vec::<Walked>::new();
    let reserved = std::cell::LazyCell::new(|| Reservations {
        auth: manifest
            .and_then(|m| m.json["auth"]["secret"].as_str())
            .map(str::to_owned),
        headers: loader
            .units
            .iter()
            .flat_map(|u| &u.file.sources)
            .flat_map(contract_lower::header_secrets)
            .map(|(name, _)| name.to_owned())
            .collect(),
    });
    let mut next = vec![module.to_path_buf()];
    while let Some(file) = next.pop() {
        if !seen.insert(file.clone()) || file.components().any(|c| c.as_os_str() == "node_modules")
        {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        let dir = file.parent().unwrap_or(app);
        let mut own = Exports::default();
        let mut direct = None;
        let mut refusal = None;
        let imports = imports(&file, &text, &mut own.names, |program, site| {
            if file == module {
                if let Ok(Some(mut export)) =
                    exact_js_admit::app_grant_export(program, &mut Default::default())
                {
                    secret_lines = std::mem::take(&mut export.secrets);
                    *grants = crate::grants::FetchGrants::read(export, &text);
                }
            }
            direct = site;
            if let Some(host) = target {
                refusal = crate::modules::HOST_OPTIONS
                    .iter()
                    .find_map(|rule| host_option(program, host, rule));
            }
        });
        if let Some(grants) = grants.as_mut().filter(|_| file == module) {
            grants.exports.clone_from(&own.names);
        }
        if let Some((message, at)) = refusal {
            let mut error = super::name_error(
                "contract-module-target-unsupported",
                message,
                line_span(&text, at),
            );
            error.file = Some(file.clone().into());
            return Err(vec![error]);
        }
        let mut local = Vec::new();
        for (spec, bindings, at) in imports {
            let site = (file.clone(), line_span(&text, at));
            if spec == "exact:http" || spec == "exact:fetch" {
                *grants = None;
            } else if spec.starts_with('.') {
                let Some(target) = ts_file(&lexical(&dir.join(&spec))) else {
                    continue;
                };
                local.push((spec.clone(), target.clone()));
                let read = bindings.names.into_iter().chain(bindings.members);
                asked.extend(read.map(|name| (target.clone(), name, Some(site.clone()))));
                if bindings.star {
                    own.files.push(target.clone());
                }
                next.push(target);
            } else if !spec.starts_with("exact:") && !spec.starts_with("node:") {
                let key = (dir.to_path_buf(), spec);
                if bindings.star {
                    own.packages.push((key.clone(), site.clone()));
                }
                let package = names.entry(key).or_default();
                package
                    .sites
                    .entry(String::new())
                    .or_insert_with(|| site.clone());
                for name in bindings
                    .names
                    .iter()
                    .chain(&bindings.members)
                    .chain(&bindings.types)
                {
                    package
                        .sites
                        .entry(name.clone())
                        .or_insert_with(|| site.clone());
                }
                package.members.extend(bindings.members);
                package.all |= bindings.all;
                package.names.extend(bindings.names);
                package.types.extend(bindings.types);
            }
        }
        exports.insert(file.clone(), own);
        walked.push(Walked {
            file,
            text,
            direct,
            local,
        });
    }
    if walked.iter().any(|w| w.direct.is_some()) {
        let host = target.or(loader.cx.page_target.as_deref());
        let collection = loader
            .units
            .iter()
            .any(|u| !u.file.collections().is_empty());
        if let Some(error) =
            secret_refusal(module, &walked, &secret_lines, &reserved, host, collection)
        {
            return Err(vec![error]);
        }
    }
    if exports.values().any(|own| !own.packages.is_empty()) {
        asked.extend(
            loader
                .data_calls()
                .into_iter()
                .map(|name| (module.to_path_buf(), name, None)),
        );
    }
    for (file, name, by) in asked {
        let mut packages = Vec::new();
        if !exported(&exports, &file, &name, &mut BTreeSet::new(), &mut packages) {
            for (key, export) in packages {
                let package = names.entry(key).or_default();
                package
                    .sites
                    .entry(name.clone())
                    .or_insert_with(|| by.clone().unwrap_or(export));
                package.members.insert(name.clone());
            }
        }
    }
    Ok(names)
}

#[cfg(feature = "ts-imports")]
type PackageExport = ((PathBuf, String), (PathBuf, Span));

/// What a TypeScript file exports by name and through `export *`.
#[cfg(feature = "ts-imports")]
#[derive(Default)]
struct Exports {
    names: BTreeSet<String>,
    files: Vec<PathBuf>,
    packages: Vec<PackageExport>,
}

/// Whether TypeScript or an installed package can export `name` from `file`.
/// If not, and always for [`WHOLE`], `packages` receives each package that `export *` reaches.
#[cfg(feature = "ts-imports")]
fn exported(
    exports: &BTreeMap<PathBuf, Exports>,
    file: &Path,
    name: &str,
    seen: &mut BTreeSet<PathBuf>,
    packages: &mut Vec<PackageExport>,
) -> bool {
    let Some(own) = exports.get(file).filter(|_| seen.insert(file.into())) else {
        return false;
    };
    packages.extend(own.packages.iter().cloned());
    own.names.contains(name)
        || name != WHOLE
            && (own.packages.iter())
                .any(|((_, id), _)| !id.starts_with("local/") && !id.starts_with("@exact/"))
        || (own.files.iter()).any(|file| exported(exports, file, name, seen, packages))
}

#[cfg(not(feature = "ts-imports"))]
fn imported(
    module: &Path,
    _app: &Path,
    _grants: &mut Option<Box<crate::grants::FetchGrants>>,
    _target: Option<&str>,
    _loader: &Loader<'_, '_>,
    _manifest: Option<&crate::Manifest>,
) -> Result<BTreeMap<(PathBuf, String), ImportedNames>, Vec<crate::CompileError>> {
    match std::fs::metadata(module) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        _ => {
            let mut error = super::name_error(
                "contract-ts-imports-disabled",
                format!(
                    "{}: cannot inspect TypeScript data module imports without `contract`'s `ts-imports` feature; rebuild `contract` with default features",
                    module.display()
                ),
                Span::default(),
            );
            error.file = Some(module.to_path_buf().into());
            Err(vec![error])
        }
    }
}

/// The file an import of `base` names, as the bake finds it: as written,
/// with a TypeScript or JavaScript extension, as a directory's index, or a
/// `.js` or `.mjs` name for the `.ts`, `.tsx` or `.mts` file it is emitted from.
fn ts_file(base: &Path) -> Option<PathBuf> {
    let text = base.to_string_lossy();
    let mut candidates: Vec<String> = [
        "",
        ".ts",
        ".tsx",
        ".mts",
        ".js",
        ".mjs",
        "/index.ts",
        "/index.js",
    ]
    .iter()
    .map(|e| format!("{text}{e}"))
    .collect();
    for (emitted, sources) in [
        (".mjs", &[".mts", ".ts", ".tsx"][..]),
        (".js", &[".ts", ".tsx"][..]),
    ] {
        if let Some(stem) = text.strip_suffix(emitted) {
            candidates.extend(sources.iter().map(|end| format!("{stem}{end}")));
        }
    }
    candidates
        .into_iter()
        .map(PathBuf::from)
        .find(|p| p.is_file())
}

/// The member that stands for every name, where code uses a namespace as a value.
const WHOLE: &str = "*";

/// Runtime imports are expression and module nodes. TypeScript import types
/// use separate AST nodes, including when nested in a type query.
#[derive(Default)]
struct ImportedNames {
    all: bool,
    names: BTreeSet<String>,
    types: BTreeSet<String>,
    /// Names read from a namespace import or requested through `export *`, or [`WHOLE`].
    members: BTreeSet<String>,
    #[cfg(feature = "ts-imports")]
    star: bool,
    /// One package can be imported by several files in the same directory.
    sites: BTreeMap<String, (PathBuf, Span)>,
}

impl ImportedNames {
    fn locate(&self, name: &str, mut error: crate::CompileError) -> crate::CompileError {
        let group = name.split_once('.').map_or(name, |(group, _)| group);
        if let Some((file, span)) = self
            .sites
            .get(name)
            .or_else(|| self.sites.get(group))
            .or_else(|| self.sites.get(""))
        {
            error.file = Some(file.clone().into());
            error.span = *span;
        }
        error
    }

    /// Whether TypeScript imports this value or reads it from a namespace.
    fn reads(&self, name: &str) -> bool {
        self.names.contains(name) || self.members.contains(name)
    }
}

#[cfg(feature = "ts-imports")]
#[derive(Default)]
struct Imports {
    rows: Vec<(String, ImportedNames, oxc_span::Span)>,
    secrets: Option<oxc_span::Span>,
    /// Each namespace binding and the index of its import in `rows`.
    namespaces: Vec<(String, usize)>,
}

/// The names that code reads from the namespace import `binding`.
#[cfg(feature = "ts-imports")]
fn members(semantic: &Semantic<'_>, binding: &str) -> BTreeSet<String> {
    let nodes = semantic.nodes();
    let symbol = semantic.scoping().get_root_binding(binding.into());
    let references = symbol
        .into_iter()
        .flat_map(|s| semantic.symbol_references(s));
    let mut read = BTreeSet::new();
    for reference in references.filter(|reference| reference.is_value()) {
        let mut id = reference.node_id();
        while matches!(
            nodes.parent_kind(id),
            AstKind::ParenthesizedExpression(_)
                | AstKind::TSNonNullExpression(_)
                | AstKind::TSAsExpression(_)
                | AstKind::TSSatisfiesExpression(_)
        ) {
            id = nodes.parent_id(id);
        }
        let names = match nodes.parent_kind(id) {
            AstKind::StaticMemberExpression(member) => Some(vec![member.property.name.to_string()]),
            AstKind::ComputedMemberExpression(member) if member.object.node_id() == id => member
                .static_property_name()
                .and_then(|name| Some(vec![name.as_str()?.to_owned()])),
            AstKind::VariableDeclarator(row)
                if row.init.as_ref().is_some_and(|init| init.node_id() == id) =>
            {
                match &row.id {
                    BindingPattern::ObjectPattern(pattern) if pattern.rest.is_none() => {
                        let names = pattern.properties.iter();
                        names
                            .map(|p| Some(p.key.static_name()?.as_str()?.to_owned()))
                            .collect()
                    }
                    _ => None,
                }
            }
            _ => None,
        };
        read.extend(names.unwrap_or_else(|| vec![WHOLE.into()]));
    }
    read
}

#[cfg(feature = "ts-imports")]
fn literal_string(literal: &oxc_ast::ast::StringLiteral<'_>) -> String {
    literal
        .value
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| literal.value.display().to_string())
}

#[cfg(feature = "ts-imports")]
impl Imports {
    fn record(&mut self, source: String, bindings: ImportedNames, span: oxc_span::Span) {
        if source == exact_js_admit::secrets::IMPORT {
            self.secrets.get_or_insert(span);
        }
        self.rows.push((source, bindings, span));
    }

    fn namespace(&mut self, source: String, star: bool, span: oxc_span::Span) {
        self.record(
            source,
            ImportedNames {
                all: true,
                star,
                // `export *` forwards names, and each is asked for by itself.
                members: (!star).then(|| WHOLE.into()).into_iter().collect(),
                ..Default::default()
            },
            span,
        );
    }
}

#[cfg(feature = "ts-imports")]
impl<'a> Visit<'a> for Imports {
    fn visit_import_expression(&mut self, node: &ImportExpression<'a>) {
        if let Expression::StringLiteral(source) = &node.source {
            self.namespace(literal_string(source), false, node.span);
        }
        walk::walk_import_expression(self, node);
    }

    fn visit_import_declaration(&mut self, node: &ImportDeclaration<'a>) {
        let source = literal_string(&node.source);
        let local = source.starts_with("local/");
        let type_only = node.import_kind.is_type();
        if type_only && !local {
            return;
        }
        let mut bindings = ImportedNames::default();
        for specifier in node.specifiers.iter().flatten() {
            let (name, ty) = match specifier {
                ImportDeclarationSpecifier::ImportNamespaceSpecifier(row) => {
                    bindings.all = !type_only;
                    if !type_only {
                        self.namespaces
                            .push((row.local.name.to_string(), self.rows.len()));
                    }
                    continue;
                }
                ImportDeclarationSpecifier::ImportDefaultSpecifier(_) => {
                    ("default".into(), type_only)
                }
                ImportDeclarationSpecifier::ImportSpecifier(row) => (
                    row.imported.name().to_string(),
                    type_only || row.import_kind.is_type(),
                ),
            };
            if ty {
                bindings.types.insert(name);
            } else {
                bindings.names.insert(name);
            }
        }
        if local
            || bindings.all
            || !bindings.names.is_empty()
            || node.specifiers.as_ref().is_none_or(|rows| rows.is_empty())
        {
            self.record(source, bindings, node.span);
        }
    }

    fn visit_export_from_declaration(&mut self, node: &ExportFromDeclaration<'a>) {
        let source = literal_string(&node.source);
        let local = source.starts_with("local/");
        if node.export_kind.is_type() && !local {
            return;
        }
        let mut bindings = ImportedNames::default();
        for row in &node.specifiers {
            let name = row.local.name().to_string();
            if node.export_kind.is_type() || row.export_kind.is_type() {
                bindings.types.insert(name);
            } else {
                bindings.names.insert(name);
            }
        }
        if local || !bindings.names.is_empty() || node.specifiers.is_empty() {
            self.record(source, bindings, node.span);
        }
    }

    fn visit_export_all_declaration(&mut self, node: &ExportAllDeclaration<'a>) {
        let source = literal_string(&node.source);
        if !node.export_kind.is_type() {
            self.namespace(source, node.exported.is_none(), node.span);
        } else if source.starts_with("local/") {
            self.rows
                .push((source, ImportedNames::default(), node.span));
        }
    }
}

#[cfg(feature = "ts-imports")]
fn host_option<'a>(
    program: &'a oxc_ast::ast::Program<'a>,
    host: &str,
    rule: &crate::modules::HostOption,
) -> Option<(String, oxc_span::Span)> {
    use oxc_ast::ast::{ObjectPropertyKind, Statement};
    let bindings = program
        .body
        .iter()
        .filter_map(|stmt| {
            let Statement::ImportDeclaration(import) = stmt else {
                return None;
            };
            (import.source.value.as_str() == Some(rule.package)).then_some(import)
        })
        .flat_map(|import| import.specifiers.iter().flatten())
        .filter_map(|spec| match spec {
            ImportDeclarationSpecifier::ImportSpecifier(row)
                if row.imported.name() == rule.operation =>
            {
                Some((row.local.name, false))
            }
            ImportDeclarationSpecifier::ImportNamespaceSpecifier(row) => {
                Some((row.local.name, true))
            }
            _ => None,
        });
    let mut bindings = bindings.peekable();
    bindings.peek()?;
    let built = SemanticBuilder::new().with_build_nodes(true).build(program);
    let semantic = &built.semantic;
    let nodes = semantic.nodes();
    for (binding, namespace) in bindings {
        let symbol = semantic.scoping().get_root_binding(binding)?;
        for reference in semantic.symbol_references(symbol) {
            let mut id = reference.node_id();
            if namespace {
                let AstKind::StaticMemberExpression(member) = nodes.parent_kind(id) else {
                    continue;
                };
                if member.property.name != rule.operation {
                    continue;
                }
                id = nodes.parent_id(id);
            }
            let AstKind::CallExpression(call) = nodes.parent_kind(id) else {
                continue;
            };
            if call.callee.node_id() != id {
                continue;
            }
            let arg = call.arguments.first().and_then(|a| a.as_expression());
            let Some(Expression::ObjectExpression(obj)) = arg.map(Expression::get_inner_expression)
            else {
                continue;
            };
            let mut known = Some(false);
            // A later spread or computed key can override an earlier option.
            for field in obj.properties.iter().rev() {
                let ObjectPropertyKind::ObjectProperty(p) = field else {
                    known = None;
                    break;
                };
                if p.computed {
                    known = None;
                    break;
                }
                if p.key.static_name().is_some_and(|key| key == rule.field) {
                    let value = p.value.get_inner_expression();
                    let absent = value.is_null()
                        || value.is_void()
                        || (value.is_undefined()
                            && semantic.is_unresolved_reference(value.node_id()));
                    // These expressions never evaluate to `undefined`. Others need their type.
                    let present = matches!(
                        value,
                        Expression::StringLiteral(_)
                            | Expression::TemplateLiteral(_)
                            | Expression::BinaryExpression(_)
                    );
                    known = (absent || present).then_some(present);
                    break;
                }
            }
            if let Some(message) = known.and_then(|present| (rule.refusal)(host, present)) {
                return Some((message, call.span));
            }
        }
    }
    None
}

#[cfg(feature = "ts-imports")]
fn imports(
    file: &Path,
    code: &str,
    exports: &mut BTreeSet<String>,
    inspect: impl for<'a> FnOnce(&'a oxc_ast::ast::Program<'a>, Option<oxc_span::Span>),
) -> Vec<(String, ImportedNames, oxc_span::Span)> {
    let source =
        oxc_span::SourceType::from_path(file).unwrap_or_else(|_| oxc_span::SourceType::ts());
    let arena = oxc_allocator::Allocator::default();
    let parsed = oxc_parser::Parser::new(&arena, code, source).parse();
    let named = parsed.module_record.exported_bindings.keys();
    exports.extend(named.map(|name| name.to_string()));
    let mut imports = Imports::default();
    imports.visit_program(&parsed.program);
    inspect(&parsed.program, imports.secrets);
    if !imports.namespaces.is_empty() {
        let built = SemanticBuilder::new()
            .with_build_nodes(true)
            .build(&parsed.program);
        for (binding, row) in &imports.namespaces {
            imports.rows[*row].1.members = members(&built.semantic, binding);
        }
    }
    imports.rows
}

#[cfg(all(test, not(feature = "ts-imports")))]
mod disabled_tests {
    #[test]
    fn typescript_data_module_refuses_when_ts_imports_is_disabled() {
        let dir = (0u64..)
            .find_map(|n| {
                let candidate = std::env::temp_dir().join(format!(
                    "exact-ts-imports-disabled-{}-{n}",
                    std::process::id()
                ));
                match std::fs::create_dir(&candidate) {
                    Ok(()) => Some(candidate),
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => None,
                    Err(error) => panic!("create temp dir {}: {error}", candidate.display()),
                }
            })
            .unwrap();
        let source = dir.join("app.contract");
        std::fs::write(&source, "component App\n  view\n    text \"Hello\"\n").unwrap();
        std::fs::write(dir.join("app.ts"), "export const data = {};\n").unwrap();
        let result = crate::compile_path_mapped(&source);
        std::fs::remove_dir_all(&dir).unwrap();
        let error = result.err().unwrap();
        assert_eq!(error.id, "contract-ts-imports-disabled", "{error}");
        assert!(error.message.contains("ts-imports"), "{error}");
    }
}

#[cfg(all(test, feature = "ts-imports"))]
mod tests {
    use super::*;

    fn specifiers(code: &str) -> Vec<String> {
        imports(Path::new("app.ts"), code, &mut BTreeSet::new(), |_, _| {})
            .into_iter()
            .map(|(spec, _, _)| spec)
            .collect()
    }

    #[test]
    fn imports_are_read_as_the_bake_reads_them() {
        let code = "import { a } from '@exact/notifications';\n\
             import type { B } from '@exact/clipboard';\n\
             import { type C } from \"zod/v4\";\n\
             export * from './local.js';\n\
             export type { D } from 'types-only';\n\
             import './side';\n\
             const later = await import(\"lazy-pkg\");\n\
             // import { d } from 'commented';\n\
             /* import { e } from 'blocked'; */\n\
             const url = 'https://example.com'; import x from 'after-url';\n\
             import type from 'named-type';\n\
             import { \"a-b\" as ab } from 'string-name';\n\
             const meta = import.meta.url;\n";
        assert_eq!(
            specifiers(code),
            [
                "@exact/notifications",
                "./local.js",
                "./side",
                "lazy-pkg",
                "after-url",
                "named-type",
                "string-name"
            ]
        );
    }

    /// A string, template or regular expression is no code: what it holds
    /// neither imports nor hides an import (ECMA-262 §12).
    #[test]
    fn a_string_or_a_comment_neither_adds_nor_drops_an_import() {
        let read = specifiers;
        assert_eq!(
            read("const note = \"/*\";\nimport { rows } from \"@exact/ledger\";\nconst end = \"*/\";\n"),
            ["@exact/ledger"]
        );
        assert_eq!(
            read("const hint = 'import { takePhoto } from \"@exact/camera\"';\nconst u = \"a//b\"; import { x } from \"@exact/real\";\n"),
            ["@exact/real"]
        );
        assert_eq!(
            read("const t = `import \"tpl\" ${await import('inside')} ${{ a: 1 }.a}`;\nimport y from 'after-template';\n"),
            ["inside", "after-template"]
        );
        assert_eq!(
            read("const r = /import \"rx\"|'/g; const q = a / b / c;\nimport z from 'after-regex';\n"),
            ["after-regex"]
        );
        assert_eq!(
            read("// a plain list, not the exact-camera view\n"),
            Vec::<String>::new()
        );
        assert_eq!(
            read("const s = \"\\\r\nimport { open } from '@exact/hid'\";\n"),
            Vec::<String>::new()
        );
        assert_eq!(
            read("\u{feff}// notes\u{2028}import\u{a0}{ open } from \"@exact/hid\";\n"),
            ["@exact/hid"]
        );
    }
}
