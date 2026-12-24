//! The sources of each used module, including packages used through a view alone.

use crate::{LowerError, Lowerer};
use contract_syntax::{File, Node};
use contract_types::{ComponentTypes, Ty};

impl Lowerer<'_> {
    pub(crate) fn declare_module_sources(
        &mut self,
        file: &File,
        root_types: &ComponentTypes,
        view: &[Node],
    ) -> Result<(), Vec<LowerError>> {
        // The seam's signatures (LLP 1027 D2), in name order; a native module's
        // names among them are routed to the native slot (LLP 1133.002 D13).
        // A used declaration's other names are there too, unread: its substitute
        // reads them (its status, the source a send answers from). An implementation
        // import also retains the interface's names, sharing its admission and instance.
        let mut sources = root_types.sources.clone();
        // A served collection uses its source, called with no arguments for a list of its rows.
        for decl in file.collections() {
            if let Some(from) = decl.served.as_ref().filter(|f| f.arguments.is_empty()) {
                let rows = Ty::List(Box::new(Ty::Record(decl.shape.clone())));
                sources
                    .entry(from.source.clone())
                    .or_insert((Vec::new(), rows));
            }
        }
        // An event the root hears uses its module too (LLP 1133.004 D6), and so
        // does a name data code alone calls (LLP 1133.011 D12), which Contract
        // never reads: a package of such names alone (`@exact/clipboard`, LLP
        // 1133.006) is used once an explicit `use` reads its declaration. So does a
        // package the app's TypeScript imports or its expanded view places.
        let views = crate::native_typed::used_extensions(&self.cx, view);
        let declaration = |m: &contract_syntax::ModuleDecl| {
            let sub: serde_json::Value = serde_json::from_str(&m.substitute).unwrap_or_default();
            (
                m.extension.clone(),
                sub["owner"].as_str().map(str::to_owned),
            )
        };
        let is_schema =
            |m: &contract_syntax::ModuleDecl| m.request.starts_with("schema:") && !m.imported;
        let used: Vec<_> = (file.modules.iter())
            .filter(|m| {
                !is_schema(m)
                    && (sources.contains_key(&m.name)
                        || m.handler.is_some()
                        || (m.data_only && !m.view_only)
                        || m.imported
                        || (declaration(m).1.is_none() && views.contains(&m.extension)))
            })
            .flat_map(|m| [declaration(m), (m.extension.clone(), None)])
            .collect();
        // An `img` scheme is one package's (LLP 1133.019 D11 item 1).
        let mut schemes: std::collections::BTreeMap<String, &str> = Default::default();
        for m in (file.modules.iter()).filter(|m| used.contains(&declaration(m))) {
            let sub: serde_json::Value = serde_json::from_str(&m.substitute).unwrap_or_default();
            let Some(scheme) = sub["images"]["scheme"].as_str() else {
                continue;
            };
            match schemes.insert(scheme.to_owned(), &m.package) {
                Some(other) if other != m.package => {
                    return Err(vec![LowerError {
                        id: "bake-scheme-twice",
                        message: format!(
                            "the image scheme `{scheme}:` is declared by {other} and by {}: a scheme is one package's, so the app uses one of them",
                            m.package
                        ),
                        span: m.span,
                    }])
                }
                _ => {}
            }
        }
        for m in file.modules.iter().filter(|m| {
            !is_schema(m)
                && used.contains(&declaration(m))
                && m.kind != contract_syntax::ModuleKind::Event
        }) {
            let options = format!("{}__options", m.name);
            let params = match self.types.shapes.map.contains_key(&options) {
                true => vec![Ty::Record(options)],
                false => Vec::new(),
            };
            // A send that answers nothing answers `unit` (LLP 1133.004 D5).
            let answers = match &m.answers {
                Some(a) => self.types.shapes.resolve(a),
                None => Ok(Ty::Unit),
            };
            if let Ok(ty) = answers {
                sources.entry(m.name.clone()).or_insert((params, ty));
            }
        }
        let fetches = self.declared_sources(file, &mut sources)?;
        for (name, (params, _)) in &sources {
            self.source_params.insert(name.clone(), params.clone());
        }
        for (name, (params, ty)) in &sources {
            let mut ids = Vec::with_capacity(params.len());
            for p in params {
                ids.push(self.ty_id(p)?);
            }
            let ty = self.ty_id(ty)?;
            let id = self.b.source(name, &ids, ty);
            if let Some(f) = fetches.get(name) {
                if let Some(secret) = &f.secret {
                    self.source_secrets.insert(name.clone(), secret.clone());
                }
                let params: Vec<&str> = f.params.iter().map(String::as_str).collect();
                let headers: Vec<(&str, &str)> = (f.headers.iter())
                    .map(|(n, v)| (n.as_str(), v.as_str()))
                    .collect();
                if let Some(field) = &f.refusal {
                    self.b.refusal(id, field);
                }
                if f.live.is_some() {
                    self.b.live(id);
                }
                self.b.fetch(
                    id,
                    &f.method,
                    &f.url,
                    &f.origin,
                    &params,
                    &headers,
                    f.body,
                    &f.document,
                    &f.pointer,
                );
            }
            if let Some(m) = file.modules.iter().find(|m| m.name == *name) {
                self.b.module(
                    id,
                    (&m.extension, &m.package),
                    &m.declared,
                    m.kind == contract_syntax::ModuleKind::Send,
                    m.live,
                    &m.request,
                    m.sync.as_deref().unwrap_or(""),
                    &m.substitute,
                );
            }
        }
        Ok(())
    }
}

/// Legacy unit sends share the Command opcode with host commands.
/// The checked source table identifies which module effects the app calls.
pub(crate) fn mark_compiled_effects(
    plan: &mut exact_plan::Plan,
    sources: &std::collections::BTreeMap<String, (Vec<Ty>, Ty)>,
) {
    for index in 0..plan.modules.len() {
        let module = &plan.modules[index];
        let name = plan.str(plan.sources[module.source.0 as usize].name);
        if !sources.contains_key(name) {
            continue;
        }
        let mut substitute: serde_json::Value =
            serde_json::from_str(plan.str(module.substitute)).unwrap_or_default();
        if substitute["effect"] == true {
            substitute["compiledEffect"] = true.into();
            plan.set_module_substitute(index, &substitute.to_string());
        }
    }
}
