//! Build and pin the selected live query worker.
use super::*;
pub(super) use exact_engine_carrier::live::{selection, Selection};
use exact_engine_carrier::{app_lock, built_queries, Supply};
use sha2::{Digest, Sha256};

/// The digest of the app's lock, if the SDK's alone does not decide the worker.
fn lock(input: &Selection) -> Result<Option<String>, String> {
    if input.supply == Supply::Sdk {
        return Ok(None);
    }
    let sdk = input.sdk.canonicalize().unwrap_or(input.sdk.clone());
    let Some(file) = app_lock(&input.data, &sdk)?.filter(|file| file.exists()) else {
        return Ok(None);
    };
    let bytes = fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    let digest = Sha256::digest(bytes).into();
    Ok(Some(exact_delivery::encode_hex(digest)))
}

/// Refuse what the data crate of the app at `root` asks of its host, for an app whose presenter
/// serves nothing.
pub(super) fn refuse_grants(root: &Path) -> Result<(), String> {
    match contract::data_grants(root)?.lines().next() {
        Some(line) => Err(format!("A Linux app with live activities or a Rust drawing cannot serve `{line}` to its Rust data source. Remove the grant or those parts of the app.")),
        None => Ok(()),
    }
}

/// Name the app's lock and grants in the receipt of its worker.
pub(super) fn pin(root: &Path, app: &mut api::App) -> Result<(), String> {
    if let Some(receipt) = api::live::receipt(app) {
        let lock = lock(&selection(root, &receipt.package)?)?;
        let serves = matches!(
            &app.payload,
            Some(api::Payload::Queries(_) | api::Payload::Providers(_))
        ) && api::live::drawing(app).is_none();
        if !serves {
            refuse_grants(root)?;
        }
        api::live::pin(app, lock, contract::data_grants(root)?);
    }
    Ok(())
}

/// Refuse a worker whose lock changed after the receipt named it.
pub(super) fn check_lock(root: &Path, app: &api::App) -> Result<(), String> {
    let Some(receipt) = api::live::receipt(app) else {
        return Ok(());
    };
    if lock(&selection(root, &receipt.package)?)? != receipt.app_lock {
        return Err("Cargo.lock changed during the build. Build again.".into());
    }
    Ok(())
}

pub(super) fn build(root: &Path, app: &api::App, release: bool) -> Result<Option<PathBuf>, String> {
    let Some(receipt) = api::live::receipt(app) else {
        return Ok(None);
    };
    let input = selection(root, &receipt.package)?;
    let cache = input.data.parent().unwrap().join(".exact/linux-queries");
    let exe = built_queries(
        &input.data,
        &input.package,
        &input.constructor,
        &input.sdk,
        &cache,
        input.supply,
        release,
    )?;
    check_lock(root, app)?;
    Ok(Some(exe))
}

#[cfg(test)]
#[path = "live_tests.rs"]
mod tests;
