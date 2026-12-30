//! Cache only complete, admitted development products from an isolated snapshot.
use super::*;
use exact_native_cache::Cache;
use std::io;

#[derive(Clone, Copy, PartialEq, Serialize)]
pub(super) enum Publication {
    Shared,
    SharedActor,
    Actor,
    Stateless,
}

impl Publication {
    pub(super) fn confined(self) -> bool {
        matches!(self, Self::Actor | Self::Stateless)
    }

    pub(super) fn actor(self) -> bool {
        matches!(self, Self::Actor | Self::SharedActor)
    }
}

/// A session actor and the other sources of its app share one native artifact.
pub fn actor_product(req: &BuildRequest<'_>, env: &PublicEnv) -> Result<Product, BuildError> {
    product(req, env, Publication::Actor, None, None, None)
}

/// Omit ESM when admission relies on the native carrier, with optional secret store and `app.rs`
/// direct functions and Contract tables exposed to `app.ts`.
pub fn stateless_product_with_direct(
    req: &BuildRequest<'_>,
    env: &PublicEnv,
    reserved: Option<&exact_js_admit::secrets::Reservations>,
    direct: Option<&direct::DirectSurface>,
) -> Result<Product, BuildError> {
    product(req, env, Publication::Stateless, None, reserved, direct)
}

type Product = (Option<String>, String, Vec<u8>);

pub fn native_product(
    req: &BuildRequest<'_>,
    env: &PublicEnv,
    actor: bool,
) -> Result<Product, BuildError> {
    product(req, env, raw_publication(actor), None, None, None)
}

fn raw_publication(actor: bool) -> Publication {
    if actor {
        Publication::SharedActor
    } else {
        Publication::Shared
    }
}

/// retain the private map for the exact output of this invocation.
pub fn native_product_with_map(
    req: &BuildRequest<'_>,
    env: &PublicEnv,
    actor: bool,
) -> Result<(Product, String), BuildError> {
    let mut map = String::new();
    let product = product(req, env, raw_publication(actor), Some(&mut map), None, None)?;
    Ok((product, map))
}

pub(super) fn product(
    req: &BuildRequest<'_>,
    env: &PublicEnv,
    publication: Publication,
    map: Option<&mut String>,
    kept: Option<&exact_js_admit::secrets::Reservations>,
    direct: Option<&direct::DirectSurface>,
) -> Result<Product, BuildError> {
    let tools = Tools::resolve()?;
    let mut roots = req.dep_root.is_none().then(snapshot::PackageRoots::default);
    let snapshot = match &mut roots {
        Some(roots) => snapshot::copy_hoisted(req, roots)?,
        None => snapshot::copy(req)?,
    };
    let build = |map: Option<&mut String>| {
        let b = build_staged(
            &tools,
            req,
            env,
            &|cmd| cmd.output(),
            roots.as_ref(),
            &snapshot,
            publication,
            direct,
        )?;
        let actor = publication.actor();
        if b.fetch.as_ref().is_some_and(|lines| {
            lines.is_empty() || exact_grants::GrantSet::parse(&lines.join("\n")).is_err()
        }) {
            let who = if actor { "dataActor" } else { "app.ts" };
            return Err(BuildError::new(
                "contract-ts-admission",
                format!(
                    "{who} needs valid `net.fetch` grants for `exact:http`. Use `export const grants = \"net.fetch https://api.example.test\"` in app.ts with your server’s origin and no path."
                ),
            ));
        }
        if let Some(why) = (b.sockets.as_ref())
            .and_then(|lines| exact_grants::GrantSet::parse(&lines.join("\n")).err())
        {
            return Err(BuildError::new(
                "contract-ts-admission",
                format!("Correct the `net.websocket` grants of app.ts: {why}"),
            ));
        }
        if actor {
            exact_js_admit::check_actor_globals(&b.bundle_mjs)
                .map_err(|why| BuildError::new("contract-ts-admission", why))?;
        }
        if kept.is_none() {
            refuse_secrets(&b)?;
        }
        let bytes = compile_ibc(&b, kept.unwrap_or(&Default::default()), actor)?;
        let manifest = if let Some(map) = map {
            let stage = snapshot.path();
            let raw = fs::read_to_string(stage.join(BUNDLE_FILENAME))?;
            let original = fs::read_to_string(stage.join(MAP))?;
            *map = admit::private_map(&raw, &b.bundle_mjs, &original)?;
            symbol_manifest(&b.manifest, &bytes, map)?
        } else {
            b.manifest_json
        };
        let esm = b
            .bundle_mjs
            .runtime_keys
            .is_empty()
            .then(|| b.bundle_mjs.to_string());
        Ok((esm, manifest, bytes))
    };
    if req.mode == BuildMode::Release || map.is_some() {
        return build(map);
    }
    let build = || build(None);
    let Some(cache) = Cache::local() else {
        return build();
    };
    let Ok(key) = key(&tools, req, &snapshot, env, publication, kept, direct) else {
        return build();
    };
    let data = cache.product(key, || {
        let product = build()?;
        serde_json::to_vec(&product).map_err(|e| bundle_error(e.to_string()))
    })?;
    serde_json::from_slice(&data).or_else(|_| build())
}

fn symbol_manifest(
    bundle: &BundleManifest,
    bytecode: &[u8],
    map: &str,
) -> Result<String, BuildError> {
    #[derive(Serialize)]
    struct Symbols<'a> {
        #[serde(flatten)]
        bundle: &'a BundleManifest,
        bytecode_sha256: String,
        source_map_sha256: String,
    }
    let symbols = Symbols {
        bundle,
        bytecode_sha256: sha256_hex(bytecode),
        source_map_sha256: sha256_hex(map.as_bytes()),
    };
    serde_json::to_string_pretty(&symbols)
        .map(|json| format!("{json}\n"))
        .map_err(|e| bundle_error(e.to_string()))
}

fn key(
    tools: &Tools,
    req: &BuildRequest<'_>,
    snapshot: &snapshot::Snapshot,
    env: &PublicEnv,
    publication: Publication,
    kept: Option<&exact_js_admit::secrets::Reservations>,
    direct: Option<&direct::DirectSurface>,
) -> io::Result<[u8; 32]> {
    let mut h = Sha256::new();
    h.update(b"native-typescript-v3");
    h.update(serde_json::to_vec(&(
        env,
        publication,
        kept.map(|reserved| (&reserved.auth, &reserved.headers)),
        direct.map(direct::DirectSurface::cache_fingerprint),
        req.entry_file,
        req.contract_dts,
        req.expected_sources,
        req.mode
            == BuildMode::Development {
                skip_typecheck: true,
            },
        req.grants.clock,
        req.grants.timers,
        req.grants.crypto_random,
    ))?);
    for path in [
        env::current_exe()?,
        tools.bundler.clone(),
        tools.checker.clone(),
    ] {
        file(&mut h, &path)?;
    }
    let library = check::library_dir(&tools.checker);
    for path in library.map(children).transpose()?.unwrap_or_default() {
        if path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("lib.") && n.ends_with(".d.ts"))
        {
            field(&mut h, path.file_name().unwrap().as_encoded_bytes());
            file(&mut h, &path)?;
        }
    }
    tree(&mut h, snapshot.path(), snapshot.path())?;
    Ok(h.finalize().into())
}

fn field(h: &mut Sha256, b: &[u8]) {
    h.update((b.len() as u64).to_le_bytes());
    h.update(b);
}

fn file(h: &mut Sha256, path: &Path) -> io::Result<()> {
    let mut hash = Sha256::new();
    io::copy(&mut fs::File::open(path)?, &mut hash)?;
    h.update(hash.finalize());
    Ok(())
}

fn children(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = fs::read_dir(dir)?
        .map(|e| e.map(|e| e.path()))
        .collect::<io::Result<Vec<_>>>()?;
    files.sort();
    Ok(files)
}

fn tree(h: &mut Sha256, root: &Path, dir: &Path) -> io::Result<()> {
    for path in children(dir)? {
        let kind = fs::symlink_metadata(&path)?.file_type();
        if kind.is_dir() {
            tree(h, root, &path)?
        } else if kind.is_file() {
            field(
                h,
                path.strip_prefix(root)
                    .unwrap()
                    .as_os_str()
                    .as_encoded_bytes(),
            );
            file(h, &path)?;
        } else {
            return Err(io::ErrorKind::InvalidInput.into());
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "native_tests.rs"]
mod tests;
