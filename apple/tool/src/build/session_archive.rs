//! Standalone sessions that need code outside the prebuilt catalogues.
use super::{
    catalogue, catalogue_flags, core_product, push_rustflags, rust_archive_in, swift_hooks,
};
use crate::{root, Result};
use exact_core_plan::host_facts::PRODUCTION;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct SessionArchive {
    pub field_defaults: bool,
    pub functions: bool,
    pub live_reads: bool,
    pub gestures: bool,
    pub ibex_carrier: bool,
    pub app_http: bool,
    pub select_control: bool,
    pub live_options: bool,
    pub switch_control: bool,
    pub grouped_rows: bool,
    pub key_routes: bool,
    pub shortcuts: bool,
    pub button_hints: bool,
    pub press_detail: bool,
    pub localized: bool,
    pub wall_clock: bool,
    pub markdown_runs: bool,
    pub bundle_version: bool,
    pub development: bool,
}

/// Opt-in pre-warm of the `ibex-carrier` staticlibs for full-stack apps (`LLP 1208`, `P9`).
/// Never run during default `prebuild` so pure Contract+Rust users pay zero Ibex build cost.
pub fn prebuild_ibex_carrier(simulator: bool) -> Result<()> {
    let target = super::catalogue::target(simulator);
    for piece in ["session", "shown", "images_shown"] {
        SessionArchive {
            ibex_carrier: true,
            ..Default::default()
        }
        .build(target, "rust-native", piece)?;
    }
    Ok(())
}

impl SessionArchive {
    pub(super) fn for_plan(
        plan: &exact_plan::Plan,
        ibex_carrier: bool,
        development_app: Option<&Path>,
    ) -> Option<Self> {
        let archive = Self {
            // An update can introduce the first read of the installed build flavor.
            development: development_app.is_some_and(|app| {
                plan.resources.iter().any(|row| {
                    plan.str(row.source) == "exactDelivery"
                        && plan.field_index(row.ty, PRODUCTION).is_some()
                }) || app.join("delivery.json").is_file()
            }),
            field_defaults: !plan.declared_defaults().is_empty(),
            functions: !plan.functions.is_empty(),
            live_reads: plan.has_live_sources(),
            gestures: swift_hooks::needs_gesture_bridge(plan),
            ibex_carrier,
            app_http: false,
            select_control: crate::selection::select_control(plan, false, false),
            live_options: exact_core_plan::select_mounts(plan).next().is_some(),
            switch_control: crate::selection::switch_control(plan, false, false),
            grouped_rows: exact_core_plan::presentation::has_grouped_rows(plan),
            key_routes: crate::selection::window_keys(plan),
            shortcuts: crate::selection::shortcuts(plan),
            button_hints: crate::selection::control_hints(plan),
            press_detail: plan.takes_mouse_record(),
            markdown_runs: crate::selection::markdown_labels(plan),
            bundle_version: exact_core_plan::host_facts::reads_bundle_version(plan),
            localized: plan.locale.is_some(),
            wall_clock: exact_origin_state::time::reads_wall_clock(plan),
        };
        (archive != Self::default()).then_some(archive)
    }

    fn recipe(
        self,
        base: &str,
        target: &str,
        catalogue: &str,
        piece: &str,
    ) -> (String, String, Vec<String>) {
        let mut dir = format!("{base}/{catalogue}");
        let mut features = Vec::new();
        let prefix = match piece {
            "session" | "image_reports" => "",
            _ => "exact-apple-session/",
        };
        if self.gestures {
            dir.push_str("-gestures");
            features.push(format!("{prefix}gestures"));
        }
        if self.ibex_carrier {
            dir.push_str("-ibex");
            features.push(format!("{prefix}ibex-carrier"));
        }

        let mut flags =
            super::session_readers(self.field_defaults, self.functions, self.live_reads);
        if self.functions {
            dir.push_str("-functions");
        }
        if self.field_defaults {
            dir.push_str("-defaults");
        }
        if self.field_defaults || self.functions {
            flags.extend_from_slice(super::release_size_flags(target, self.development));
        }
        if self.live_reads {
            dir.push_str("-live");
        }
        catalogue_flags(&mut flags, catalogue, false);
        let shortcuts = self.shortcuts && !flags.contains(&"exact_native");
        for (needed, suffix, flag) in [
            (shortcuts, "-shortcuts", "exact_shortcuts"),
            (self.button_hints, "-advisory", "exact_advisory"),
            (self.press_detail, "-press-detail", "exact_press_detail"),
            (catalogue.ends_with("-images"), "", "exact_vector_images"),
            (self.app_http, "-http", "exact_app_http"),
            (self.markdown_runs, "-markdown", "exact_apple_markdown"),
            (self.development, "-development", super::IOS_DEVELOPMENT),
            (self.key_routes, "-keys", "exact_key_routes"),
            (self.select_control, "-select", "exact_select_control"),
            (self.live_options, "-live-options", "exact_live_options"),
            (self.switch_control, "-switch", "exact_switch_control"),
            (self.grouped_rows, "-grouped", "exact_grouped_rows"),
            (
                self.bundle_version,
                "-bundle-version",
                "exact_bundle_version",
            ),
            (self.localized, "-localized", "exact_localized"),
            (self.wall_clock, "-wall-clock", "exact_wall_clock"),
        ] {
            if needed {
                dir.push_str(suffix);
                flags.extend(["--cfg", flag]);
            }
        }
        let package = format!("exact-apple-{}", piece.replace('_', "-"));
        let mut args = rust_archive_in(target, &dir, &package);
        if !features.is_empty() {
            args.extend(["--features".into(), features.join(",")]);
        }
        push_rustflags(&mut args, &flags);
        args.push("--message-format=json-render-diagnostics".into());
        (package, format!("exact_apple_{piece}"), args)
    }

    pub(super) fn build(self, target: &str, catalogue: &str, piece: &str) -> Result<PathBuf> {
        let workspace = root();
        let directory = std::env::var_os("EXACT_HOURLY_PRIVATE_TARGET")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("target/skelios"));
        let base = directory
            .to_str()
            .ok_or("the session archive path is not UTF-8")?;
        let (_, library, mut args) = self.recipe(base, target, catalogue, piece);
        let cargo = catalogue::device_cargo(&workspace, &directory, &mut args)?;
        core_product::run_archive(cargo, &args, &library)
    }
}

#[cfg(test)]
#[path = "session_archive_tests.rs"]
mod tests;
