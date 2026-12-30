//! Background Wear OS data changes for one path declared by the app.
use super::{libraries::Libraries, write, Result};
use exact_module_schema::android::Component;
use std::path::Path;

pub(super) const LIBRARY: &str = "com.google.android.gms:play-services-wearable";
pub(super) const BASE: &str = "dev.exact.wear.WearDataService";
const FILTER: &str = r#"<intent-filter><action android:name="com.google.android.gms.wearable.DATA_CHANGED"/><data android:scheme="wear" android:host="*" android:path=""#;
const END: &str = r#""/></intent-filter>"#;

pub(super) struct Listener {
    name: String,
    path: String,
}

pub(super) fn declared(app: &Path, config: &serde_json::Value) -> Result<Option<Listener>> {
    if config["host"]["android"]["wearableListenerService"].is_null() {
        return Ok(None);
    }
    let manifest = crate::hybrid_verify::app_manifest(app)?;
    Ok(listener(&manifest))
}

fn listener(manifest: &contract::Manifest) -> Option<Listener> {
    let row = &manifest.json["host"]["android"]["wearableListenerService"];
    Some(Listener {
        name: row["name"].as_str()?.into(),
        path: row["path"].as_str()?.into(),
    })
}

pub(super) fn is_listener(component: &Component) -> bool {
    let [filter] = component.filters.as_slice() else {
        return false;
    };
    filter
        .strip_prefix(FILTER)
        .and_then(|data| data.strip_suffix(END))
        .is_some_and(|path| path.starts_with('/') && !path.contains('"'))
}

impl Listener {
    pub(super) fn check(&self, libraries: &mut Libraries, linked: bool) {
        if !linked {
            libraries.refusals.push(format!(
                "host.android.wearableListenerService names {} but the app links no local Android module. Import a call or a view of the module that defines this class in the app.",
                self.name
            ));
        } else if !libraries.has_wear_library {
            libraries.refusals.push(format!(
                "host.android.wearableListenerService names {}. Add {LIBRARY} to the SDK of a linked Android module or supply its AARs beside the module's Kotlin.",
                self.name
            ));
        }
    }

    pub(super) fn stage(self, dir: &Path, libraries: &mut Libraries, linked: bool) -> Result<()> {
        self.check(libraries, linked);
        write(
            dir,
            "WearDataService.kt",
            include_str!("WearDataService.kt"),
        )?;
        let path = self.path;
        let filter = format!("{FILTER}{path}{END}");
        libraries.declare(Component {
            element: "service".into(),
            name: self.name,
            attributes: [("exported".into(), "true".into())].into(),
            metadata: Default::default(),
            properties: Default::default(),
            filters: vec![filter],
        });
        Ok(())
    }
}

/// Check the service in the signed APK, including when only the APK is available.
pub(crate) fn verify(tree: &str, manifest: Option<&contract::Manifest>) -> Result<()> {
    use crate::verify::{attribute, quoted};
    const SERVICE: &str = "          E: service ";
    const ACTION: &str = "                  E: action ";
    const DATA: &str = "                  E: data ";
    const NAME: &str = "name(0x01010003)";
    const EVENT: &str = "com.google.android.gms.wearable.DATA_CHANGED";
    const ERROR: &str =
        "The APK disagrees with host.android.wearableListenerService. Rebuild the APK.";
    let expected = manifest.and_then(listener);
    let event = format!(":{NAME}=\"{EVENT}\"");
    let mut found = false;
    let mut lines = tree.split_inclusive('\n').peekable();
    while let Some(line) = lines.next() {
        if !line.starts_with(SERVICE) {
            continue;
        }
        let mut block = line.to_owned();
        while let Some(row) = lines.next_if(|row| row.starts_with("           ")) {
            block.push_str(row);
        }
        if !block.contains(&event) {
            continue;
        }
        let value = |element, key| {
            let values = attribute(&block, element, key)?;
            (values.len() == 1).then(|| values[0])
        };
        let name = value(SERVICE, NAME).and_then(quoted).ok_or(ERROR)?;
        let path = value(DATA, "path(0x0101002a)")
            .and_then(quoted)
            .ok_or(ERROR)?;
        if found
            || block.lines().count() != 10
            || !block.contains("              E: intent-filter ")
            || value(SERVICE, "exported(0x01010010)") != Some("true")
            || value(ACTION, NAME).and_then(quoted) != Some(EVENT)
            || value(DATA, "scheme(0x01010027)").and_then(quoted) != Some("wear")
            || value(DATA, "host(0x01010028)").and_then(quoted) != Some("*")
            || name.is_empty()
            || !path.starts_with('/')
            || expected
                .as_ref()
                .is_some_and(|row| row.name != name || row.path != path)
        {
            return Err(ERROR.into());
        }
        found = true;
    }
    if manifest.is_some() && found != expected.is_some() {
        return Err(ERROR.into());
    }
    Ok(())
}
