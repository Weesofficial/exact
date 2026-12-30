//! A linked module supplies the session and children of the Android media browser.
use super::{libraries::Libraries, write, Result};
use exact_module_schema::android::Component;
use std::path::Path;

pub(super) const BASE: &str = "dev.exact.media.CatalogService";
pub(super) const ACTION: &str = "android.media.browse.MediaBrowserService";

pub(super) struct Browser {
    name: String,
}

pub(super) fn name(manifest: &contract::Manifest) -> Option<&str> {
    manifest.json["host"]["android"]["mediaBrowserService"]["name"].as_str()
}

pub(super) fn declared(app: &Path, config: &serde_json::Value) -> Result<Option<Browser>> {
    if config["host"]["android"]["mediaBrowserService"].is_null()
        && !app.join(".shells/app.json").is_file()
    {
        return Ok(None);
    }
    let manifest = crate::hybrid_verify::app_manifest(app)?;
    Ok(name(&manifest).map(|name| Browser { name: name.into() }))
}

fn filter() -> String {
    format!(r#"<intent-filter><action android:name="{ACTION}"/></intent-filter>"#)
}

pub(super) fn is_browser(component: &Component) -> bool {
    component.filters == [filter()]
}

impl Browser {
    pub(super) fn check(&self, linked: bool) -> Result<()> {
        if linked {
            return Ok(());
        }
        Err(format!("host.android.mediaBrowserService names {} but the app links no local Android module. Import a call or view from the module that defines this class.", self.name))
    }

    pub(super) fn stage(&self, dir: &Path, libraries: &mut Libraries) -> Result<()> {
        write(dir, "CatalogService.kt", include_str!("CatalogService.kt"))?;
        libraries.declare(Component {
            element: "service".into(),
            name: self.name.clone(),
            attributes: [("exported".into(), "true".into())].into(),
            metadata: Default::default(),
            properties: Default::default(),
            filters: vec![filter()],
        });
        Ok(())
    }
}
