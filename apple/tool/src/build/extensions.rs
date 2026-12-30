//! Compiled iOS extensions bring their own executable, plist and resources.
use super::*;
use ::plist::Value;
use exact_apple_stamp::fs_confined::{join_confined, read_no_follow, write_file_mode};
use exact_apple_stamp::plist::apfs_fold;
use exact_toolchain_api::macho;
use std::collections::BTreeSet;

pub(super) fn paths(manifest: &contract::Manifest, simulator: bool) -> impl Iterator<Item = &str> {
    let sdk = if simulator { "simulator" } else { "device" };
    manifest.json["host"]["ios"]["extensions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(move |row| row[sdk].as_str())
}

fn plain_files(path: &Path, output: Option<&Path>) -> Result<()> {
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let to = output.map(|dir| dir.join(entry.file_name()));
        if kind.is_dir() {
            if let Some(dir) = &to {
                fs::create_dir(dir)?;
            }
            plain_files(&entry.path(), to.as_deref())?;
        } else if kind.is_file() {
            if let Some(file) = to {
                let bytes = read_no_follow(&entry.path()).map_err(|e| e.to_string())?;
                write_file_mode(&file, &bytes, macho::executable_bit(&entry.metadata()?))
                    .map_err(|e| e.to_string())?;
            }
        } else {
            return Err(format!(
                "Supply regular files and directories only. Replace {}.",
                entry.path().display()
            )
            .into());
        }
    }
    Ok(())
}

#[derive(Debug)]
pub struct Compiled {
    pub(super) path: PathBuf,
    pub(super) id: String,
    pub(super) executable: String,
}

fn inspect(path: &Path, simulator: bool) -> Result<(String, String)> {
    plain_files(path, None)?;
    let bytes = read_no_follow(&path.join("Info.plist")).map_err(|e| e.to_string())?;
    let info = Value::from_reader(std::io::Cursor::new(bytes))
        .map_err(|e| format!("Supply a valid Info.plist. {e}"))?;
    let field = |key: &str| {
        key.split('.')
            .try_fold(&info, |dict, part| dict.as_dictionary()?.get(part))
            .and_then(Value::as_string)
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| format!("Set {key} in Info.plist."))
    };
    field("NSExtension.NSExtensionPointIdentifier")?;
    let id = field("CFBundleIdentifier")?;
    let executable = field("CFBundleExecutable")?;
    if Path::new(executable).file_name() != Some(executable.as_ref()) {
        return Err("Set CFBundleExecutable to a file name in the extension.".into());
    }
    let file = path.join(executable);
    let binary = read_no_follow(&file).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    if !macho::executable_bit(&fs::metadata(&file)?) {
        return Err(format!("Give {executable} execute permission.").into());
    }
    macho::verify_ios_extension(&binary, executable, simulator)
        .map_err(|error| error.to_string())?;
    Ok((id.to_owned(), executable.to_owned()))
}

/// Return the signing inputs from the selected products while validating their plists.
pub fn check(
    root: &Path,
    manifest: &contract::Manifest,
    app: &str,
    simulator: bool,
) -> Result<Vec<Compiled>> {
    let mut compiled = Vec::new();
    let json = &manifest.json;
    let mut names = BTreeSet::new();
    let mut ids = BTreeSet::new();
    for (present, file, suffix) in [
        (
            actor::has_widget_bundle(manifest),
            widgets::EXTENSION,
            "widgets",
        ),
        (
            json.get("share_target").is_some(),
            share_target::EXTENSION,
            "share",
        ),
    ] {
        if present {
            names.insert(apfs_fold(file));
            ids.insert(format!("{app}.{suffix}").to_ascii_lowercase());
        }
    }
    if json.get("watch").is_some() {
        ids.insert(manifest.watch_bundle_id(app).to_ascii_lowercase());
    }
    for name in paths(manifest, simulator) {
        let problem = |why: String| Failure::check(format!("host.ios.extensions: {name}: {why}"));
        let path = join_confined(root, name).map_err(|e| problem(e.to_string()))?;
        if path.extension().is_none_or(|ext| ext != "appex") || !path.is_dir() {
            return Err(problem(
                "Name a compiled .appex folder relative to app.json.".into(),
            ));
        }
        let file = format!("PlugIns/{}", path.file_name().unwrap().to_string_lossy());
        if !names.insert(apfs_fold(&file)) {
            return Err(problem(format!(
                "Another extension uses {file}. Rename the product."
            )));
        }
        let (id, executable) = inspect(&path, simulator).map_err(|e| problem(e.to_string()))?;
        if !id.starts_with(&format!("{app}."))
            || exact_apple_stamp::plist::validate_bundle_id(&id).is_err()
        {
            return Err(problem(format!(
                "Change CFBundleIdentifier {id} to a valid ID beginning with {app}."
            )));
        }
        if !ids.insert(id.to_ascii_lowercase()) {
            return Err(problem(format!(
                "Another bundle uses {id}. Choose a unique CFBundleIdentifier."
            )));
        }
        compiled.push(Compiled {
            path: file.into(),
            id,
            executable,
        });
    }
    Ok(compiled)
}

/// Use the signing projections before a profile supplies the team and App ID prefix.
/// Compiled extensions request no groups.
pub fn app_groups(
    manifest: &contract::Manifest,
    id: &str,
    compiled: Vec<Compiled>,
) -> std::collections::BTreeMap<String, Vec<String>> {
    use exact_apple_stamp::{plist::Entitlements, SdkTarget};
    let app = Entitlements::new(manifest, id, SdkTarget::Simulator, false, false, false);
    let mut bundles = std::collections::BTreeMap::new();
    for extension in
        publication::declared_extensions(&app, manifest, false, compiled, SdkTarget::Simulator)
            .into_values()
    {
        bundles.insert(
            extension.entitlements.application_identifier,
            extension.entitlements.application_groups,
        );
    }
    if manifest.json.get("watch").is_some() {
        let watch = app.watch_app(manifest);
        bundles.insert(watch.application_identifier, watch.application_groups);
    }
    if !bundles.is_empty() || !app.application_groups.is_empty() {
        bundles.insert(app.application_identifier, app.application_groups);
    }
    bundles
}

fn copy_product(root: &Path, name: &str, to: &Path) -> Result<()> {
    let from = join_confined(root, name).map_err(|e| e.to_string())?;
    fs::create_dir(to)?;
    if to.canonicalize()?.starts_with(from.canonicalize()?) {
        return Err("Choose an output directory outside the extension.".into());
    }
    plain_files(&from, Some(to))
}

pub(super) fn package(ctx: &swift_link::SwiftLinkInputs<'_>) -> Result<()> {
    for name in paths(ctx.manifest, ctx.options.simulator) {
        let from = ctx.app_dir.join(name);
        let to = ctx.bundle.join("PlugIns").join(from.file_name().unwrap());
        fs::create_dir_all(to.parent().unwrap())?;
        copy_product(ctx.app_dir, name, &to)?;
        if ctx.options.simulator {
            publication::sign_simulator(&to)?;
        }
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn copying_rechecks_the_product_and_its_contents() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let name = "Keyboard.appex";
        let product = root.join(name);
        fs::create_dir(&product)?;
        symlink(&product, root.join("Link.appex"))?;
        let link = copy_product(root, "Link.appex", &root.join("one"));
        symlink("absent", product.join("dictionary"))?;
        let resource = copy_product(root, name, &root.join("two"));
        fs::remove_file(product.join("dictionary"))?;
        let _socket = std::os::unix::net::UnixListener::bind(product.join("s"))?;
        let socket = copy_product(root, name, &root.join("three"));
        assert!(
            link.is_err() && resource.is_err() && socket.is_err(),
            "{link:?} {resource:?} {socket:?}"
        );
        Ok(())
    }
}
