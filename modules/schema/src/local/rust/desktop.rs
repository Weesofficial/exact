//! The library that a program on Linux or Windows loads for a provider written in Rust
//! (LLP 1172.008.003 D3).
use super::build::{self, Provider};
use crate::{codegen, local, ModuleSchema, Target};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

const INTERFACE: &str = include_str!("../../../../rust-runtime/interface.rs");
const LIBRARY: &str = include_str!("../../../../rust-runtime/library.rs");
const OUTPUT: &str = include_str!("../../../../rust-runtime/output.rs");

/// The start of each library's name.
pub const PREFIX: &str = "exact_module_";

const ENTRY: &str = r#"#[allow(dead_code)]
mod api;
#[path = "ModuleSource"]
mod implementation;
#[allow(dead_code)]
mod interface;
mod json;
mod library;
#[allow(dead_code)]
mod module;

static INTERFACE: interface::Interface = interface::Interface {
    decode: ModuleDecoder,
    ..library::interface::<api::Provider>(ModuleBuild)
};

#[unsafe(no_mangle)]
extern "C" fn exact_module() -> *const interface::Interface {
    &INTERFACE
}
"#;

/// What follows the entry of a module with a stream.
const STREAMS: &str = "
use module::Json;
mod output;
#[allow(dead_code)]
mod stream;
";

#[derive(Clone)]
pub struct Library {
    slug: String,
    api: String,
    target: Target,
    streams: bool,
    /// Names what the library is built from. The program refuses another.
    pub build: u64,
}

impl Library {
    /// None if the module has a provider for `target` alone. `digest` is what the app's release
    /// records of the provider.
    pub fn select(
        schema: &ModuleSchema,
        target: Target,
        digest: &str,
    ) -> Result<Option<Self>, String> {
        if !super::selected(schema, target) {
            return Ok(None);
        }
        let slug = local::slug(&schema.package_id)?;
        let api = codegen::generate_rust_provider(schema, target).map_err(|error| {
            // The host's own provider takes no bytes, so it is neither the reason nor the remedy.
            if schema.has_bytes() {
                return error;
            }
            let own = match target {
                Target::Windows => codegen::generate_windows(schema),
                _ => codegen::generate_linux(schema),
            };
            let host = target.as_str();
            // When the host has no such declaration at all, that is the reason.
            own.err().unwrap_or(format!(
                "{error}. To keep the declaration, write modules/{slug}/{host}/lib.rs"
            ))
        })?;
        // The record has the provider's files, and the declaration is in its interface.
        let hash = Sha256::digest([digest, &api].concat());
        Ok(Some(Self {
            slug: slug.into(),
            api,
            target,
            streams: !schema.streams.is_empty(),
            build: hash[..8]
                .iter()
                .fold(0, |n, &byte| n << 8 | u64::from(byte)),
        }))
    }

    /// The name of the file beside the program.
    pub fn file(&self) -> String {
        let extension = match self.target {
            Target::Windows => "dll",
            _ => "so",
        };
        format!("{PREFIX}{}.{extension}", self.slug.replace('-', "_"))
    }

    /// Compile the provider of `app` and put the library in `out`. `cache` belongs to the app.
    pub fn build(&self, app: &Path, cache: &Path, triple: &str, out: &Path) -> Result<(), String> {
        let module = app.join("modules").join(&self.slug);
        let provider = Provider::new(module.join("rust"), super::inputs(&module)?)?;
        let mut arguments = Vec::new();
        if triple.contains("linux") {
            // Name a missing system library now and not at the first call.
            arguments.push("-Clink-arg=-Wl,-z,defs".into());
        }
        let mut entry = ENTRY.replace("ModuleBuild", &self.build.to_string());
        if self.target == Target::Linux {
            arguments.extend(["--cfg", "exact_linux_images"].map(String::from));
            entry = entry.replace("ModuleDecoder", "library::decoder::<api::Provider>()");
        } else {
            entry = entry.replace("ModuleDecoder", "None");
        }
        let mut sources = vec![
            ("api.rs", &*self.api),
            ("interface.rs", INTERFACE),
            ("json.rs", build::JSON),
            ("library.rs", LIBRARY),
            ("later.rs", build::LATER),
            ("module.rs", build::MODULE),
        ];
        if self.target == Target::Windows {
            arguments.extend(["--cfg", "exact_app_window"].map(String::from));
        }
        if self.streams {
            arguments.extend(["--cfg", "exact_streams"].map(String::from));
            entry += STREAMS;
            sources.extend([("output.rs", OUTPUT), ("stream.rs", build::STREAM)]);
        }
        let built = provider.build(&build::Library {
            // Not the slug alone, because Cargo's folder beside this one is `target`.
            stage: &cache.join(format!("{PREFIX}{}", self.slug)),
            target: triple,
            kind: "cdylib",
            entry: &entry,
            sources: &sources,
            variables: &[("CARGO_PROFILE_RELEASE_STRIP", "symbols".as_ref())],
            arguments: &arguments,
        })?;
        let copy = out.join(self.file());
        fs::copy(&built, copy).map_err(|e| format!("{}: {e}", built.display()))?;
        Ok(())
    }
}
