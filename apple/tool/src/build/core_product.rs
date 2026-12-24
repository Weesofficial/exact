//! Select a catalogue session or compile the links for a dedicated product (LLP 1190 C8).
use super::*;
use std::process::Command;

#[path = "watch_state.rs"]
mod watch_state;

/// A product with a session archive of its own: Hello on the incremental core, the same
/// build with the current engine in the core's place, or the stampable `dev-device` host
/// linked against `exact_core_link::dynamic(StyleColumn::Web)` (LLP 1242 D2.2).
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Own {
    Core,
    Seed,
    Tier2,
    DynamicCore,
}

impl Own {
    /// What names the product apart from the default one: its directory and identifier,
    /// and the build option that asks for it.
    fn suffix(self, observed: bool) -> &'static str {
        match (self, observed) {
            (Self::Core, false) => "-core",
            (Self::Seed, false) => "-core-seed",
            (Self::Tier2, false) => "-tier2",
            (Self::DynamicCore, _) => "-dev-device",
            (Self::Core, true) => "-core-observed",
            (Self::Seed, true) => "-core-seed-observed",
            (Self::Tier2, true) => "-tier2-observed",
        }
    }
}

/// What a build holds of a product with a session archive of its own: which of the pair
/// it is, if either, whether it reports the host's launch mark on a device, and the core
/// links generated for its plan.
#[derive(Default)]
pub(super) struct Selected {
    pub(super) module_host: bool,
    pub(super) account_files: bool,
    pub(super) packages: super::native_views::local::Packages,
    pub(super) config: CoreArchivePlan,
    development: bool,
    text_root: bool,
    own: Option<Own>,
    /// Whether this is the second link of a pair, observed even on device.
    pub(super) observed: bool,
    stress_lab: bool,
    /// The manifest declares `background_tasks`: the app links `ExactBackgroundAdapter` and
    /// `apple/background/BackgroundHost.swift` (`LLP 1266.003`).
    pub(super) background_tasks: bool,
    /// The app's id and the states that the watch trial's phone build sends.
    pub(super) watch_state: Option<(String, Vec<String>)>,
    pub(super) links: Option<String>,
    pub(super) delivery: Option<delivery::LinkedValues>,
}

impl Options {
    pub(super) fn development(simulator: bool) -> Self {
        Self {
            development: true,
            ..Self::release(simulator)
        }
    }

    pub(super) fn release(simulator: bool) -> Self {
        Self {
            simulator,
            development: false,
            reference: false,
        }
    }
}

fn product_for(
    options: Options,
    app: &str,
    source: &Path,
    own: Own,
    observed: bool,
) -> Result<Product> {
    // The reference app links no engine: a build of it under this product's name would
    // be measured as a product it is not.
    if options.reference {
        let named = &own.suffix(false)[1..];
        return Err(Failure::usage(
            exact_diag::ids::CLI_UNEXPECTED_ARGUMENT,
            format!(
                "reference builds the engine-free reference app, which has no engine for {named} to choose; name reference or {named}, not both"
            ),
        ));
    }
    let action = if observed {
        BuildAction::LinkObserved(own)
    } else {
        BuildAction::LinkOwn(own)
    };
    options.link_standalone(app, source, action)
}

fn hello(options: Options, own: Own, observed: bool) -> Result<Product> {
    let source = products::app_source("hello");
    product_for(options, "hello", &source, own, observed)
}

/// Build hello on the incremental core (LLP 1190 C8): a second, explicit build beside the
/// default one on the current engine, under its own product name and identifier.
pub fn build_core(options: Options) -> Result<Product> {
    hello(options, Own::Core, false)
}

/// The core product's build with the current engine in the core's place: the pair its
/// bytes and launch are read against, and the link the forbidden-object gate must refuse.
#[doc(hidden)]
pub fn build_core_seed(options: Options) -> Result<Product> {
    hello(options, Own::Seed, false)
}

/// Build the Tier-2 inline text vertical slice (`apps/tier2-text/app.contract`, `LLP 1186.003` D4):
/// `exact-text` + session-local `CoreTextShaper` + `CTFontDrawGlyphs` rendering.
pub fn build_tier2(options: Options) -> Result<Product> {
    let source = products::app_source("tier2-text");
    product_for(options, "tier2-text", &source, Own::Tier2, false)
}

/// Build any app whose plan the incremental core admits whole, on the core.
pub fn build_app_core(options: Options, app: &str) -> Result<Product> {
    build_app_core_from(options, app, &products::app_source(app))
}

/// Build any app source whose plan the incremental core admits whole, on the core.
pub fn build_app_core_from(options: Options, app: &str, source: &Path) -> Result<Product> {
    product_for(options, app, source, Own::Core, false)
}

/// Link an app selected by source path, preserving the identity declared in app.json.
pub fn build_path(options: Options, app: &str, source: &Path, core: bool) -> Result<Product> {
    options.link_standalone(app, source, BuildAction::LinkPath { core, out: None })
}

/// Require an explicit identity for a standalone Simulator app.
pub fn build_simulator_app(app: &str, source: &Path) -> Result<Product> {
    Options::release(true).link_standalone(app, source, BuildAction::LinkSimulatorApp)
}

/// The paired build of any app on the current engine using the core product's own recipe.
#[doc(hidden)]
pub fn build_app_core_seed(options: Options, app: &str) -> Result<Product> {
    let source = products::app_source(app);
    product_for(options, app, &source, Own::Seed, false)
}

/// Build the stampable unsigned physical-device development host (`dev-device`,
/// `PLATFORM_IOS = 2`) on `engine/core` with `StyleColumn::Web`, live clock, and
/// unconditional `URLSession` transport, compiled without `-D RESIDENT` (LLP 1242 D2.2).
pub fn build_dev_device() -> Result<Product> {
    hello(Options::development(false), Own::DynamicCore, false)
}

/// The pair linked again for a device with the host's launch mark compiled in, the core
/// first: release products under identifiers of their own, unsigned. The shipping pair
/// links none of it.
pub fn build_observed_pair() -> Result<[Product; 2]> {
    let device = Options::release(false);
    Ok([
        hello(device, Own::Core, true)?,
        hello(device, Own::Seed, true)?,
    ])
}

impl Selected {
    pub(super) fn for_build(action: &BuildAction<'_>, development: bool) -> Self {
        Self {
            development,
            ..Self::of(action)
        }
    }

    pub(super) fn of(action: &BuildAction<'_>) -> Self {
        let (own, observed) = match action {
            BuildAction::ModuleHost(_) => (Some(Own::DynamicCore), false),
            BuildAction::LinkPath { core: true, .. } | BuildAction::LinkSimulatorApp => {
                (Some(Own::Core), false)
            }
            BuildAction::LinkOwn(own) => (Some(*own), false),
            BuildAction::LinkObserved(own) => (Some(*own), true),
            _ => (None, false),
        };
        Self {
            own,
            module_host: matches!(action, BuildAction::ModuleHost(_)),
            observed,
            stress_lab: own == Some(Own::Tier2),
            ..Self::default()
        }
    }

    /// Whether the product builds on the incremental core.
    pub(super) fn is_core(&self) -> bool {
        self.module_host || matches!(self.own, Some(Own::Core | Own::Tier2))
    }

    /// Whether the product selects the Tier-2 inline text stack (`LLP 1186.003` D4).
    pub(super) fn is_tier2(&self) -> bool {
        self.own == Some(Own::Tier2)
    }

    pub(super) fn select_app_providers(
        &mut self,
        plan: &exact_plan::Plan,
        manifest: &serde_json::Value,
        standalone: bool,
    ) -> std::result::Result<(), String> {
        self.config.timer_delays = plan.has_timer_delays();
        self.config.button_hints = selection::control_hints(plan);
        let per_app = standalone && !matches!(self.own, Some(Own::Seed | Own::DynamicCore));
        self.config.button_metrics = per_app && super::button_metrics::sized(plan);
        self.config.playback =
            crate::admit::playback(plan, manifest, per_app).map_err(|(_, message)| message)?;
        let local = (!self.account_files && super::native_views::local::has_calls(plan))
            || super::native_views::local::has_views(plan);
        reject_if!(local && !standalone =>
            "Local Swift providers require a standalone UIKit app".into());
        self.config.clipboard_writer = super::clipboard::select(plan, manifest, standalone)?;
        self.background_tasks = manifest
            .get("background_tasks")
            .and_then(serde_json::Value::as_array)
            .is_some_and(|entries| !entries.is_empty());
        reject_if!(self.background_tasks && !per_app =>
            "background_tasks require a per-app standalone UIKit product with ExactBackgroundAdapter linked".into());
        if let Some((_, message)) = exact_apple_stamp::classify::unlinked_wakelock(plan) {
            reject_if!(!standalone => message.into());
            self.config.wakelock = true;
        }
        if let Some((_, message)) = exact_apple_stamp::classify::unlinked_field_decorations(plan) {
            reject_if!(!per_app => message.into());
            self.config.field_decorations = true;
        }
        if let Some((_, message)) = exact_apple_stamp::classify::unlinked_orientationlock(plan) {
            reject_if!(!per_app => message.into());
            self.config.orientationlock = true;
        }
        if let Some((_, message)) = exact_apple_stamp::classify::unlinked_intersect(plan) {
            reject_if!(!per_app => message.into());
            self.config.geometry_observers = true;
        }
        let hatches = self.packages.has_hatches() || selection::scroll_edge_bar(plan);
        self.config.hatches = hatches;
        reject_if!(hatches && !per_app =>
            "UIKit element hatches require a per-app standalone UIKit archive".into());
        let screen = self.config.wakelock || self.config.orientationlock;
        if !self.config.playback.audio
            && !self.config.playback.video_policy
            && self.config.data_actor.is_none()
            && !local
            && !self.config.field_decorations
            && !hatches
            && !(standalone && self.config.clipboard_writer)
            && !self.config.geometry_observers
            && !screen
            && !(per_app && self.config.timer_delays)
            && !self.config.button_metrics
        {
            return Ok(());
        }
        match self.own {
            None => self.own = Some(Own::Core),
            Some(Own::Core | Own::Tier2) => {}
            Some(Own::DynamicCore) if self.module_host => {}
            Some(Own::Seed | Own::DynamicCore) => {
                return Err(
                    "Swift providers require a per-app core or Tier-2 UIKit archive".into(),
                );
            }
        }
        Ok(())
    }

    pub(super) fn configure_plan_providers(
        &mut self,
        plan: &exact_plan::Plan,
        manifest: &serde_json::Value,
        (has_canvas, resident, origin): (bool, bool, bool),
    ) -> Result<()> {
        super::native_views::configure(&mut self.packages, has_canvas, resident)?;
        if self.module_host {
            self.packages.enable_installed_abi();
        }
        self.config.positions = !has_canvas && !resident && keyed_translation(plan);
        let standalone = !resident && !origin && !has_canvas && !self.config.worlds;
        self.select_app_providers(plan, manifest, standalone)
            .map_err(Into::into)
    }

    pub(super) fn native_inputs(&self, native_hints: bool, worker: bool) -> bool {
        self.config.geometry_observers || (native_hints && !worker)
    }

    pub(super) fn link_intersections(&self, swift: &mut String, worker: bool) {
        if self.config.geometry_observers {
            swift.push_str(&format!(
                "let observerDisplayNoneMask: UInt32 = {}\n",
                exact_scene::state::DISPLAYNONE
            ));
            swift.push_str(include_str!("../../../scene/GeometryObservers.swift"));
            swift.push_str(include_str!("../../../swift/Intersections.swift"));
            swift.push_str(if worker {
                "func geometryCanDefer(_ scene: Snapshot) -> Bool { scene.authority != nil }\n"
            } else {
                "func geometryCanDefer(_ scene: Snapshot) -> Bool { false }\n"
            });
        }
    }

    pub(super) fn select_session_archive(
        &self,
        plan: Option<&exact_plan::Plan>,
        dedicated_base: bool,
        ibex_carrier: bool,
        development_app: Option<&Path>,
    ) -> (bool, Option<SessionArchive>) {
        let dedicated = self.is_some() || dedicated_base;
        let archive = plan
            .filter(|_| !dedicated)
            .and_then(|plan| SessionArchive::for_plan(plan, ibex_carrier, development_app));
        (dedicated, archive)
    }

    /// Auto-promotes an ordinary or core product to Tier-2 inline text (`LLP 1186.003` D1)
    /// without attaching the demo Stress Lab overlay.
    pub(super) fn promote_tier2(&mut self) -> bool {
        if matches!(self.own, None | Some(Own::Core)) {
            self.own = Some(Own::Tier2);
            return true;
        }
        false
    }

    /// Whether to link the interactive benchmark & Stress Lab overlay (`apps/tier2-text`).
    pub(super) fn has_tier2_stress_lab(&self) -> bool {
        self.is_tier2() && self.stress_lab
    }

    /// Selects `exact_apple_world` on a core product when the app declares `worlds`.
    pub(super) fn set_worlds(&mut self, worlds: bool) {
        self.config.worlds = worlds;
        if worlds && self.own.is_none() {
            self.own = Some(Own::Core);
        }
    }

    /// Compiles the launch mark's report into the observed link and `GlyphTextView.swift`
    /// into a Tier-2 product, and into no other.
    pub(super) fn mark(&self, sources: &mut Vec<PathBuf>) {
        sources.swift(self.observed, "swift/LaunchMark");
        if self.is_tier2() {
            sources.push(root().join("apple/selection/GlyphLayout.swift"));
            sources.push(root().join("apple/swift/GlyphTextView.swift"));
            sources.swift(self.has_tier2_stress_lab(), "tests/swift/Tier2StressLab");
        }
    }

    /// Extra Apple frameworks and link-time invariants required by an opt-in product
    /// (`CoreText` for Tier-2 text; `_exact_snapshot_admits_canvas` for Canvas/World).
    pub(super) fn link_frameworks(&self, canvas: bool, has_engine: bool, args: &mut Vec<String>) {
        if self.is_tier2() {
            args.extend(swift_args("-framework", ["CoreText", "CoreFoundation"]));
        }
        if has_engine && (canvas || self.config.worlds) {
            args.extend(swift_args(
                "-Xlinker",
                ["-u", "_exact_snapshot_admits_canvas"],
            ));
        }
    }

    pub(super) fn apply_plist(&self, opts: &mut exact_apple_stamp::plist::PlistOptions) {
        self.packages.apply_plist(opts);
        if self.config.playback.background {
            opts.add_background_modes(["audio".into()]);
        }
    }

    /// The property list, which names an observed link's product to the mark it reports: a
    /// signed bundle keeps that name under any identifier.
    pub(super) fn named(&self, plist: String) -> String {
        match self.own.filter(|_| self.observed) {
            Some(own) => plist.replace(
                "</dict></plist>",
                &format!(
                    "<key>ExactObserved</key><string>{}</string></dict></plist>",
                    &own.suffix(false)[1..]
                ),
            ),
            None => plist,
        }
    }

    /// Whether the product links a session archive of its own, outside the catalogue.
    pub(super) fn is_some(&self) -> bool {
        self.own.is_some()
    }

    pub(super) fn is_dynamic_core(&self) -> bool {
        self.own == Some(Own::DynamicCore)
    }

    /// The module SDK uses the dynamic core with its own set of readers (LLP 1242 D2).
    pub(super) fn is_stamp_device(&self) -> bool {
        self.is_dynamic_core() && !self.module_host
    }

    pub(super) fn vector_data(
        &self,
        plan: &exact_plan::Plan,
        resident: bool,
        canvas: bool,
    ) -> std::result::Result<Option<Vec<u8>>, String> {
        use exact_apple_stamp::vectors;
        (!canvas && (resident || self.is_stamp_device() || vectors::needed(plan)))
            .then(|| vectors::bake(plan))
            .transpose()
    }

    pub(super) fn is_shared_host(&self) -> bool {
        self.module_host || self.is_dynamic_core()
    }

    fn fixed_text_root(&self, plan: &exact_plan::Plan) -> bool {
        !self.development
            && !self.packages.selected()
            && !self.config.delivery_check
            && exact_core_plan::plain_text_root(plan)
            && plan.populated_tables_mask() & !exact_plan::input::TEXT_ROOT_TABLES == 0
    }

    pub(super) fn base_session(&mut self, plan: &exact_plan::Plan) -> &'static str {
        self.text_root = self.fixed_text_root(plan);
        if self.text_root {
            "session"
        } else {
            // Transport exports the general session. Without a request entry
            // the linker strips the carrier.
            "transport"
        }
    }

    pub(super) fn select_plan_updates(&mut self, updates: bool, ibc: Option<&[u8]>) {
        if let Some(links) = &mut self.links {
            select_code(links, updates, ibc);
        }
    }

    pub(super) fn select_haptic_commands(
        &mut self,
        plan: &exact_plan::Plan,
        hooks: &swift_hooks::SwiftHooks,
    ) -> bool {
        let needed = exact_core_plan::haptic_commands_required(plan)
            || self.is_dynamic_core()
            || hooks.resident
            || hooks.delivery != swift_hooks::DeliveryHooks::None;
        self.config.worker_haptics = hooks.worker_engine && needed;
        needed
    }

    /// What names the product apart from the default one; nothing for the default.
    pub(super) fn suffix(&self) -> &'static str {
        self.own.map_or("", |own| own.suffix(self.observed))
    }

    /// For a product on the core, the links generated for its plan and its registry in
    /// place of the current engine's: no link registry, since the links are compiled into
    /// the engine, and no routed entries. In the registry's place the host passes null for
    /// a session that opens its root at creation, and a word the session never reads for
    /// one whose first open is the host's. A plan the core does not admit whole is
    /// refused by the keys it lacks. Any other product keeps what it has.
    pub(super) fn register(
        &mut self,
        plan: &exact_plan::Plan,
        map: Option<&contract::SourceMap>,
        router: bool,
        images: bool,
        native_hints: bool,
        scene_admission: bool,
        header: &mut String,
        registry: &mut String,
    ) -> Result<()> {
        self.config.switch_control = exact_core_plan::needs_switch(plan);
        self.config.grouped_rows = exact_core_plan::presentation::has_grouped_rows(plan);
        self.config.section_reorder = exact_core_plan::lists::uses_section_reorder(plan);
        if !self.text_root && !matches!(self.own, Some(Own::Core | Own::Tier2 | Own::DynamicCore)) {
            return Ok(());
        }
        self.config.images = images;
        if matches!(self.own, Some(Own::Core | Own::Tier2)) {
            self.config.markdown_runs = crate::selection::markdown_labels(plan);
            self.config.select_control = exact_core_link::plan_uses_select(plan);
            self.config.live_options = exact_core_plan::select_mounts(plan).next().is_some();
            self.config.key_routes = crate::selection::window_keys(plan);
            self.config.bundle_version = exact_core_plan::host_facts::reads_bundle_version(plan);
            self.config.localized = plan.locale.is_some();
            self.config.wall_clock = exact_origin_state::time::reads_wall_clock(plan);
            self.config.root_settings = plan.root_settings_required();
            let mut gaps = exact_core_link::ProductGaps::default();
            let development = self.development && self.packages.can_reuse_host();
            let links = self.config.emit_links(
                plan,
                self.is_tier2(),
                native_hints.then_some(scene_admission),
                development,
                &mut gaps,
            );
            self.links = Some(links.map_err(|reason| {
                let failure = map.and_then(|map| crate::admit::paint_failure(plan, map, &gaps));
                let message =
                    format!("the incremental core does not admit this plan whole: {reason}");
                failure.unwrap_or_else(|| Failure::finding(message, &build_fix("device")))
            })?);
            if !self.development && !self.config.worlds {
                self.delivery = Some(delivery::LinkedValues::collect(plan, images)?);
            }
        }
        header.clear();
        if self.is_tier2() {
            header.push_str(swift_hooks::TIER2_TEXT_C_HEADER);
            if self.has_tier2_stress_lab() {
                header.push_str(swift_hooks::TIER2_STRESS_LAB_C_HEADER);
            }
        }
        let entries = if router {
            ""
        } else {
            "extension SessionView { func presentEntries() throws {} }\n"
        };
        let image_shims = if images { CORE_IMAGE_SHIMS } else { "" };
        *registry = format!("import UIKit\n{OPENS}\n{entries}{image_shims}");
        // A fixed label has no commands, callbacks or changing links.
        if self.text_root || self.own == Some(Own::Core) && self.fixed_text_root(plan) {
            registry.push_str(
                r"struct FixedTextPublication {
  var sequence: UInt64 { get { 0 } set {} }
  var unapplied: Bool { get { false } set {} }
  var failure: String? { get { nil } set {} }
}
func initialPublication(_: SessionView.Type) -> FixedTextPublication { .init() }
",
            );
        }
        if self.text_root {
            registry.push_str(
                "@inline(__always) func fixedTextRoot(_: SessionView) -> Bool { true }\n",
            );
        }
        Ok(())
    }

    pub(super) fn emit_wall_clock(
        &self,
        archive: Option<SessionArchive>,
        worker: bool,
        header: &mut String,
        registry: &mut String,
    ) {
        if self.config.wall_clock || self.is_dynamic_core() || archive.is_some_and(|a| a.wall_clock)
        {
            link_wall_clock(header, registry, worker, false);
            let localized = self.config.localized
                || self.is_dynamic_core()
                || archive.is_some_and(|a| a.localized);
            *registry += "@MainActor private var wallClockNotifications: [Notification.Name] { [UIApplication.significantTimeChangeNotification, .NSSystemTimeZoneDidChange";
            if localized {
                *registry += ", NSLocale.currentLocaleDidChangeNotification";
            }
            *registry += "] }\n";
            *registry += include_str!("../../../swift/WallClock.swift");
        }
    }

    /// Wire `exact_images_sizes` for a core product with images to the session or captured
    /// archive's real `image_sizes` entry instead of a no-op stub (`LLP 1224.000` D2).
    pub(super) fn emit_image_sizes(
        &self,
        selected_inputs: Option<captured_inputs::CapturedInputs>,
        worker_engine: bool,
        header: &mut String,
        registry: &mut String,
    ) {
        return_if!(!self.config.images);
        let prefix = CapturedInputs::session_prefix(selected_inputs, worker_engine);
        let symbol = format!("{prefix}image_sizes");
        *header += &format!(
            "bool {symbol}(void *, const ExactSceneNaturalImageSize *, size_t, const uint8_t *, size_t);\n"
        );
        *registry += &format!("let exact_images_sizes = {symbol}\n");
    }

    fn ios_plan(
        &self,
        development: bool,
        (catalogue, target, piece): (&str, &str, &str),
        host_requires_std: bool,
    ) -> CoreArchivePlan {
        CoreArchivePlan {
            target: target.into(),
            development,
            catalogue: catalogue.into(),
            piece: piece.into(),
            tier2: self.is_tier2(),
            tier2_stress_lab: self.has_tier2_stress_lab(),
            host_requires_std,
            app_modules: self.packages.calls,
            app_module_views: self.packages.local_views(),
            bundle_version: self.config.bundle_version || self.config.delivery_check,
            ..self.config.clone()
        }
    }

    /// The archive the product links: its own session archive, built in its directory, or
    /// for every other product the catalogue's `piece` under `prebuilt`.
    pub(super) fn archive(
        &self,
        out: &Path,
        options: Options,
        prebuilt: &Path,
        (catalogue, target, piece): (&str, &str, &str),
        host_requires_std: bool,
    ) -> Result<PathBuf> {
        match self.own {
            Some(Own::DynamicCore) => dynamic_archive(out, options, (catalogue, piece), self),
            Some(_) => {
                let plan = self.ios_plan(
                    options.development,
                    (catalogue, target, piece),
                    host_requires_std,
                );
                let archive = build_target_core_archive(out, &plan, self.links.as_deref())?;
                #[cfg(unix)]
                if self.delivery.is_some() {
                    let deps = fs::read_to_string(archive.with_extension("d"))?;
                    let source = out.join("core-links.rs");
                    reject_if!(!catalogue::dependencies(&deps)?.any(|p| p == source)
                        || fs::read_to_string(source).ok() != self.links =>
                        "The archive did not compile the selected evaluator and styles. Rebuild without Cargo overrides.".into());
                }
                Ok(archive)
            }
            None => Ok(prebuilt.join(format!(
                "{catalogue}/{target}/release/libexact_apple_{piece}.a"
            ))),
        }
    }
}

/// What a core product's host passes where another product passes its link registry.
const OPENS: &str = "func appLinks(_ openAtCreation: Bool = true) -> UnsafeMutableRawPointer? { openAtCreation ? nil : UnsafeMutableRawPointer(bitPattern: 1) }";

/// Core products with images publish `ImageSource` and `ImageStyle` directly through the
/// primary scene tables, so `ImageHost.swift` reads sources from `exact_snapshot_side_text`
/// without linking the companion image archive.
pub(super) const CORE_IMAGE_SHIMS: &str = "\
func exact_images_snapshot_source(_ raw: UnsafeRawPointer?, _ id: UInt32, _ count: UnsafeMutablePointer<Int>?) -> UnsafePointer<UInt8>? {
  exact_snapshot_side_text(raw, SceneTable.imagesource.rawValue, UInt64(id), count)
}
";

/// Map a supported core product piece to its Cargo package and library target name.
fn package_for(piece: &str) -> Option<(&'static str, &'static str)> {
    match piece {
        "session" => Some(("exact-apple-session", "exact_apple_session")),
        "transport" => Some(("exact-apple-transport", "exact_apple_transport")),
        "shown" => Some(("exact-apple-shown", "exact_apple_shown")),
        "inputs" => Some(("exact-apple-inputs", "exact_apple_inputs")),
        _ => None,
    }
}

/// Core products support the session, transport, shown, and inputs archives of the
/// base, typography, native, admission, and vector catalogues, in both release and development builds.
fn admit(_development: bool, catalogue: &str, piece: &str) -> Result<(&'static str, &'static str)> {
    let base = catalogue.strip_suffix("-images").unwrap_or(catalogue);
    let family = base
        .strip_prefix("rust-vectors")
        .or_else(|| base.strip_prefix("rust"));
    let supported = matches!(family, Some("" | "-typography" | "-native" | "-admission"));
    package_for(piece).filter(|_| supported).ok_or_else(|| {
        Failure::finding(
            format!(
                "a core product's session has no {piece} archive of the {catalogue} catalogue; build this product on the current engine"
            ),
            &build_fix("device"),
        )
    })
}

/// A host that accepts replacement bytecode needs the full native prelude.
pub fn select_code(links: &mut String, updates: bool, ibc: Option<&[u8]>) {
    if updates {
        exact_core_link::enable_plan_updates(links);
    } else if let Some(ibc) = ibc {
        links.push_str(&exact_js_ibex::links::for_module(ibc));
    }
}

/// Bind the wall clock refresh entry to the object that owns this session's engine.
pub fn link_wall_clock(header: &mut String, swift: &mut String, worker: bool, origin: bool) {
    let owner = match (origin, worker) {
        (true, _) => "origin_view",
        (_, true) => "worker",
        _ => "session",
    };
    let entry = format!("exact_{owner}_refresh_wall_clock");
    *header += &format!("bool {entry}(void *);\n");
    *swift += &format!("let refreshSessionWallClock = {entry}\n");
}

/// The directory, under a product's own, that its session archive is built in, and the
/// cfg that selects the core in it. The catalogue shares the cfg for fixed text.
const DIRECTORY: &str = "rust-core";
const DIRECTORY_TIER2: &str = "rust-core-tier2";
const DYNAMIC_DIRECTORY: &str = "rust-core-dynamic";
const REMAP: [&str; 2] = [
    "--remap-path-prefix=.=exact3",
    "--remap-path-prefix=/rustc/=/rustc/",
];
const SELECTS: &str = "exact_core_product";
const DYNAMIC: &str = "exact_core_dynamic";
const NO_STD: &str = "exact_core_no_std";
const SHARED_SETTINGS: &str = "exact_shared_settings";
const TIER2_TEXT: &str = "exact_tier2_text";

fn core_archive_args(directory: &str, target: &str, piece: &str) -> Vec<String> {
    let (package, _) = package_for(piece).expect("admitted core product piece");
    let mut args = strings(&[
        "rustc",
        "--locked",
        "--offline",
        "--message-format=json-render-diagnostics",
    ]);
    args.extend(staticlib_args(target, directory, package));
    args
}

fn recipe_for_plan(directory: &str, plan: &CoreArchivePlan, links: Option<&str>) -> Vec<String> {
    let target = &plan.target;
    let catalogue = &plan.catalogue;
    let piece = plan.piece.as_str();
    let mut args = core_archive_args(directory, target, piece);
    let text = if plan.tier2_stress_lab {
        "tier2-stress-lab"
    } else {
        "tier2-text"
    };
    let actor = plan.data_actor.is_some();
    let modules = plan.app_modules;
    let mut features = selected([
        (plan.tier2, text),
        (plan.gestures, "gestures"),
        (modules, "app-modules"),
        (!modules && plan.app_module_views, "app-module-views"),
        (actor, "data-actor"),
        (plan.ibex_carrier && !actor, "ibex-carrier"),
        (plan.clipboard_writer, "clipboard-writer"),
    ])
    .map(|name| {
        if piece == "session" || (name == "clipboard-writer" && matches!(piece, "inputs" | "shown"))
        {
            name.to_owned()
        } else {
            format!("exact-apple-session/{name}")
        }
    })
    .collect::<Vec<_>>();
    let force = |args: &mut Vec<String>, name: &str, value: &str| {
        args.extend([
            "--config".into(),
            format!("env.{name}.value={value:?}"),
            "--config".into(),
            format!("env.{name}.force=true"),
        ]);
    };
    if let Some(name) = &plan.data_actor {
        force(&mut args, "EXACT_DATA_ACTOR", name);
    }
    if plan.worker_haptics {
        features.push("worker-haptics".to_owned());
    }
    if !features.is_empty() {
        args.extend(["--features".into(), features.join(",")]);
    }
    let mut flags: Vec<&str> = Vec::new();
    if links.is_some() {
        flags.extend(REMAP);
    }
    catalogue_flags(&mut flags, catalogue, plan.images);
    // AppKit module packs need these callbacks even without a per-plan links file.
    flags.extend(cfgs([
        (plan.app_http, "exact_app_http"),
        (plan.worlds, "exact_apple_world"),
        (actor, "exact_data_actor"),
        (plan.tier2, TIER2_TEXT),
        (plan.switch_control, "exact_switch_control"),
        (plan.select_control, "exact_select_control"),
        (plan.live_options, "exact_live_options"),
        (plan.grouped_rows, "exact_grouped_rows"),
        (plan.section_reorder, "exact_section_reorder"),
        (plan.button_hints, "exact_advisory"),
        (plan.press_detail, "exact_press_detail"),
        (plan.root_settings, "exact_root_settings"),
        (plan.localized, "exact_localized"),
        (plan.watch_state, "exact_watch_state"),
        (plan.wall_clock, "exact_wall_clock"),
        (plan.bundle_version, "exact_bundle_version"),
    ]));
    if let Some(links) = links {
        flags.extend(["--cfg", SELECTS]);
        flags.extend(cfgs([
            (
                plan.positions
                    && !plan.appkit_host
                    && !plan.development
                    && flags.contains(&"exact_native"),
                "exact_positions",
            ),
            (plan.delivery_check, "exact_delivery_check"),
            // An update can bring Markdown to an app that has none.
            (
                !(plan.markdown_runs
                    || plan.delivery_check
                    || plan.development
                    || plan.appkit_host),
                "exact_no_markdown",
            ),
            (!plan.timer_delays, "exact_literal_timers"),
            (plan.button_metrics, "exact_button_metrics"),
            (plan.sheet_return, "exact_sheet_return"),
            (plan.modal_blur, "exact_modal_blur"),
            (plan.key_routes, "exact_key_routes"),
            (plan.bar_menus, "exact_bar_menus"),
            (plan.leading_titles, "exact_leading_titles"),
            (plan.shortcut_rows, "exact_shortcuts"),
            (plan.invokers, "exact_invokers"),
            (plan.arrangement, "exact_arrangement"),
            (plan.hatches, "exact_hatches"),
            (plan.file_picker, "exact_file_input"),
            (plan.file_cancel, "exact_file_cancel"),
            (plan.slider_text, "exact_slider_text"),
            (plan.bound_path, "exact_bound_path"),
            (plan.date_picker, "exact_date_input"),
            (plan.field_length, "exact_field_length"),
            (plan.field_decorations, "exact_field_decorations"),
            (plan.orientationlock, "exact_orientationlock"),
            (plan.playback.audio, "exact_audio"),
            (plan.playback.video_policy, "exact_video_policy"),
            (plan.wakelock, "exact_wakelock"),
            (plan.uses_no_std(), NO_STD),
        ]));
        args.push("--config".into());
        args.push("profile.release.panic=\"abort\"".into());
        force(&mut args, "EXACT_CORE_LINKS", links);
    }
    flags.extend(host_cfgs(plan, links));
    flags.extend_from_slice(release_size_flags(target, plan.development));
    push_rustflags(&mut args, &flags);
    args
}

/// Cargo's arguments for the stampable `dev-device` dynamic-core archive (LLP 1242 D2.2):
/// isolated in `rust-core-dynamic` with `exact_core_dynamic` so per-app core products never
/// depend on `exact-core-link`, `exact-runner`, or `exact-kernel` (P9).
fn dynamic_recipe(
    directory: &str,
    target: &str,
    catalogue: &str,
    piece: &str,
    images: bool,
    extra_cfgs: &[&str],
) -> Vec<String> {
    let mut args = core_archive_args(directory, target, piece);
    args.extend(strings(&["--config", "profile.release.panic=\"abort\""]));
    let mut flags = REMAP.to_vec();
    let ios = !extra_cfgs.contains(&"exact_host_appkit");
    flags.extend(cfgs([
        (true, SELECTS),
        (true, DYNAMIC),
        (true, "exact_selection_events"),
        (true, "exact_bar_menus"),
        (ios, "exact_leading_titles"),
        (true, "exact_arrangement"),
        (true, "exact_date_input"),
        (true, "exact_field_length"),
        (true, "exact_wall_clock"),
        (true, "exact_localized"),
        (catalogue.starts_with("rust-vectors"), "exact_bound_path"),
        (ios, IOS_DEVELOPMENT),
        (ios, "exact_modal_blur"),
        (ios, "exact_key_routes"),
        (ios, "exact_press_detail"),
        (ios, "exact_advisory"),
        (ios, "exact_file_input"),
        (ios, "exact_file_cancel"),
        (true, "exact_composition"),
        (ios, "exact_switch_control"),
        (ios, "exact_grouped_rows"),
        (ios, "exact_section_reorder"),
        (true, "exact_select_control"),
        (ios, "exact_live_options"),
    ]));
    catalogue_flags(&mut flags, catalogue, images);
    if flags.contains(&"exact_native") {
        flags.extend(["--cfg", "exact_apple_markdown"]);
    }
    flags.extend(extra_cfgs.iter().flat_map(|&cfg| ["--cfg", cfg]));
    push_rustflags(&mut args, &flags);
    args
}

fn ios_dynamic_recipe(
    directory: &str,
    target: &str,
    (catalogue, piece): (&str, &str),
    host: &Selected,
) -> Vec<String> {
    let mut args = dynamic_recipe(directory, target, catalogue, piece, host.config.images, &[]);
    let features = match (host.module_host, piece) {
        (false, _) => "exact-apple-session/gestures",
        (true, "session") => "app-modules,clipboard-writer",
        (true, _) => "exact-apple-session/app-modules,clipboard-writer",
    };
    args.extend(strings(&["--features", features]));
    args
}

fn dynamic_archive(
    out: &Path,
    options: Options,
    (catalogue, piece): (&str, &str),
    host: &Selected,
) -> Result<PathBuf> {
    let (_, library) = admit(options.development, catalogue, piece)?;
    let dir = out.join(DYNAMIC_DIRECTORY);
    let target = catalogue::target(options.simulator);
    let mut args = ios_dynamic_recipe(archive_path(&dir)?, target, (catalogue, piece), host);
    let cargo = catalogue::device_cargo(&root(), &dir, &mut args)?;
    run_archive(cargo, &args, library)
}

fn core_directory(out: &Path, tier2: bool) -> PathBuf {
    out.join(if tier2 { DIRECTORY_TIER2 } else { DIRECTORY })
}

fn archive_path(path: &Path) -> Result<&str> {
    path.to_str()
        .ok_or_else(|| "the core product's output path is not UTF-8".into())
}

fn core_links(out: &Path, source: &str) -> Result<String> {
    let path = out.join("core-links.rs");
    // Cargo tracks this include! by timestamp. Keep an unchanged archive fresh.
    if fs::read(&path).as_deref().ok() != Some(source.as_bytes()) {
        fs::write(&path, source)?;
    }
    Ok(archive_path(&path)?.to_owned())
}

/// Shared single-archive Apple Core-product recipe plan (`LLP 1252` D1.2, `P11`).
#[derive(Clone, Debug, Default)]
pub struct CoreArchivePlan {
    pub target: String,
    pub deployment_target: Option<String>,
    pub development: bool,
    pub catalogue: String,
    pub piece: String,
    pub images: bool,
    pub worlds: bool,
    pub tier2: bool,
    /// Enable the `gestures` Cargo feature alongside `--cfg exact_apple_world` or
    /// `--cfg exact_tier2_text` when a world or Tier-2 product declares a gesture.
    pub gestures: bool,
    pub tier2_stress_lab: bool,
    pub literal_colours: bool,
    /// Emit DWARF line tables inside the release staticlib so macOS `dsymutil` captures Rust
    /// symbols before `strip -S -x` strips the shipping executable (`LLP 1258.002` D3).
    pub debug_info: bool,
    /// Enable `Host::Appkit` snapshot validation in `apple/src/snapshot.rs` (`LLP 1258.001` D1).
    pub appkit_host: bool,
    /// A virtualized AppKit list presents a local WebKit document on the worker.
    pub mac_reader: bool,
    pub reader_links: bool,
    pub mac_table: bool,
    pub mac_type_select: bool,
    pub list_selection: bool,
    pub selection_events: bool,
    pub mac_paste: bool,
    pub composition: bool,
    pub field_length: bool,
    pub mac_replacements: bool,
    pub mac_focus: bool,
    pub mac_text_export: bool,
    pub mac_export_check: bool,
    pub markdown_runs: bool,
    pub geometry_observers: bool,
    /// Swift entry points that need the full session even in the minimal scene catalogue.
    pub host_requires_std: bool,
    pub paint_order: bool,
    pub positions: bool,
    /// Enable `ibex-carrier` when `app.ibc` ships beside `app.contract` (LLP 1208, P9).
    pub ibex_carrier: bool,
    pub app_http: bool,
    pub data_actor: Option<String>,
    pub app_modules: bool,
    pub app_module_views: bool,
    pub worker_haptics: bool,
    pub delivery_check: bool,
    pub clipboard_writer: bool,
    /// The plan binds `wakelock`: the archive compiles its holders (`exact_wakelock`) and
    /// the app links `Wakelock.swift`.
    pub wakelock: bool,
    pub field_decorations: bool,
    pub orientationlock: bool,
    pub playback: crate::admit::Playback,
    pub bar_menus: bool,
    pub leading_titles: bool,
    pub shortcut_rows: bool,
    pub button_hints: bool,
    pub press_detail: bool,
    pub invokers: bool,
    pub interest: bool,
    pub arrangement: bool,
    pub hatches: bool,
    pub key_routes: bool,
    pub file_picker: bool,
    pub file_cancel: bool,
    pub slider_text: bool,
    pub bound_path: bool,
    pub date_picker: bool,
    pub select_control: bool,
    pub live_options: bool,
    pub switch_control: bool,
    pub grouped_rows: bool,
    pub section_reorder: bool,
    pub localized: bool,
    pub wall_clock: bool,
    pub bundle_version: bool,
    pub button_metrics: bool,
    pub sheet_return: bool,
    pub modal_blur: bool,
    pub root_settings: bool,
    pub watch_state: bool,
    /// An AppKit plan that opens a second window and persists root state: its
    /// windows tell each other about a save (`exact_shared_settings`, LLP 1172.009 E7).
    pub shared_settings: bool,
    pub timer_delays: bool,
    pub mac_store: Option<PathBuf>,
    pub mac_store_package: Option<mac_store::Package>,
    /// Names of app calls routed to the native store.
    pub mac_store_sources: Vec<String>,
}

fn keyed_translation(plan: &exact_plan::Plan) -> bool {
    use exact_core_plan::BindingKey;
    use exact_plan::RegionKind;
    plan.theme.is_empty()
        && plan.nodes.iter().enumerate().any(|(i, node)| {
            let Some(arm) = node.arm else { return false };
            if node.parent.is_some()
                || node.node_type != exact_schema::NodeType::View as u8
                || !node.handlers.is_empty()
                || !node.bindings.iter().any(|id| {
                    let b = plan.binding(id);
                    b.is_style(exact_schema::StyleId::Translate)
                        && exact_core_plan::literal_value(plan, &b).is_none()
                })
            {
                return false;
            }
            let parent = Some(exact_plan::NodesId(i as u32));
            let arms = std::iter::successors(Some(arm), |&a| plan.region(plan.arm(a).region).arm);
            arms.map(|a| plan.region(plan.arm(a).region).kind)
                .find(|kind| *kind != RegionKind::When)
                == Some(RegionKind::Each)
                && !plan.nodes.iter().any(|n| n.parent == parent)
                && !plan.regions.iter().any(|r| r.parent == parent)
        })
}

impl CoreArchivePlan {
    /// Read the stacking requirement from the same selection the engine will open.
    pub fn emit_links(
        &mut self,
        plan: &exact_plan::Plan,
        tier2: bool,
        scene_admission: Option<bool>,
        development: bool,
        gaps: &mut exact_core_link::ProductGaps,
    ) -> std::result::Result<String, String> {
        use exact_core_plan::AdmissionHost::{AppKit, UIKit};
        let (links, mask) = exact_core_link::emit_apple_with_sites(
            plan,
            self.images,
            tier2,
            if self.appkit_host { AppKit } else { UIKit },
            scene_admission,
            development,
            gaps,
        )?;
        self.invokers = exact_core_plan::native_tables::uses_invokers(plan);
        self.paint_order = mask & exact_core_plan::PAINT_ORDER != 0;
        Ok(links)
    }

    /// The minimal generated session omits styled text, identifier and window entry points.
    /// Swift link selection and the archive's Rust flags must agree on this ABI.
    pub fn uses_no_std(&self) -> bool {
        !self.development
            && !self.host_requires_std
            && !self.paint_order
            && !self.bundle_version
            && !self.root_settings
            && !self.button_metrics
            && !self.images
            && !self.worlds
            && !self.tier2
            && !self.gestures
            && !self.ibex_carrier
            && !self.app_modules
            && !self.clipboard_writer
            && self.mac_store.is_none()
            && self.catalogue == "rust"
            && self.piece == "session"
    }
}

/// Build the exact `cargo rustc` arguments for a single Apple Core-product staticlib
/// archive (`session`, `shown`, `inputs`, or `transport`), shared by iOS and macOS (`P11`).
pub fn core_archive_recipe(
    directory: &str,
    plan: &CoreArchivePlan,
    links_path: Option<&str>,
) -> Result<Vec<String>> {
    admit(plan.development, &plan.catalogue, &plan.piece)?;
    let screen = plan.wakelock || plan.orientationlock;
    reject_if!(links_path.is_none() && (plan.playback.audio || plan.playback.video_policy || plan.hatches || screen || plan.shortcut_rows || plan.field_decorations) =>
        "Generate per-app links for media playback, hatches, shortcuts, field decorations, wakelock or orientationlock.".into());
    let mut args = recipe_for_plan(directory, plan, links_path);
    if plan.debug_info {
        args.extend(strings(&[
            "--config",
            "profile.release.debug=\"line-tables-only\"",
        ]));
    }
    Ok(args)
}

fn host_cfgs(
    plan: &CoreArchivePlan,
    links_path: Option<&str>,
) -> impl Iterator<Item = &'static str> {
    let dynamic =
        plan.development && links_path.is_none() && (plan.app_modules || plan.app_module_views);
    let inputs = plan.piece == "inputs";
    let calls = inputs && (plan.ibex_carrier || plan.mac_store.is_some());
    let mac = plan.appkit_host;
    cfgs([
        (!mac && plan.development, IOS_DEVELOPMENT),
        (plan.mac_store.is_some(), "exact_mac_store"),
        (plan.literal_colours, "exact_no_scene_colours"),
        (mac, "exact_host_appkit"),
        (mac && dynamic, SELECTS),
        (mac && dynamic, DYNAMIC),
        (mac && plan.shared_settings, SHARED_SETTINGS),
        (mac && plan.interest, "exact_interest"),
        (plan.geometry_observers, "exact_geometry_observers"),
        (plan.markdown_runs, "exact_apple_markdown"),
        (plan.selection_events, "exact_selection_events"),
        (plan.composition, "exact_composition"),
        (mac && plan.selection_events, "exact_mac_selection"),
        (mac && plan.mac_paste, "exact_mac_paste"),
        (mac && plan.mac_focus, "exact_mac_focus"),
        (mac && plan.mac_replacements, "exact_mac_replacements"),
        (mac && plan.mac_text_export, "exact_mac_text_export"),
        (mac && plan.mac_export_check, "exact_mac_export_check"),
        (mac && plan.mac_reader, "exact_mac_reader"),
        (mac && plan.reader_links, "exact_reader_links"),
        (mac && plan.mac_table, "exact_mac_table"),
        (mac && plan.mac_type_select, "exact_mac_type_select"),
        (mac && plan.list_selection, "exact_list_selection"),
        (mac && inputs && plan.app_modules, "exact_mac_modules"),
        (mac && calls && plan.data_actor.is_none(), "exact_mac_calls"),
    ])
}

/// Build a stampable dynamic-core staticlib archive for a target (`aarch64-apple-darwin` on macOS)
/// supporting full scene admission, typography, native hints, images, and vectors (`LLP 1252` D1.3).
pub fn build_target_dynamic_core_archive(
    out: &Path,
    target: &str,
    deployment_target: Option<&str>,
) -> Result<PathBuf> {
    let piece = "inputs";
    let catalogue = "rust-vectors-admission-images";
    let (_, library) = admit(true, catalogue, piece)?;
    fs::create_dir_all(out)?;
    let directory = out.join(DYNAMIC_DIRECTORY);
    let mut cfgs = vec!["exact_no_scene_colours"];
    if target.ends_with("-darwin") {
        cfgs.extend([
            "exact_host_appkit",
            "exact_mac_selection",
            "exact_interest",
            "exact_mac_focus",
            "exact_geometry_observers",
        ]);
    }
    let mut args = dynamic_recipe(
        archive_path(&directory)?,
        target,
        catalogue,
        piece,
        true,
        &cfgs,
    );
    let mut cargo = catalogue::device_cargo(&root(), &directory, &mut args)?;
    if let Some(deploy) = deployment_target {
        cargo.env("MACOSX_DEPLOYMENT_TARGET", deploy);
    }
    run_archive(cargo, &args, library)
}

/// Compile one Apple Core-product staticlib archive for `plan` (e.g. `aarch64-apple-darwin`
/// on macOS) and return the path Cargo emitted (`LLP 1252` D1.2, `P11`).
pub fn build_target_core_archive(
    out: &Path,
    plan: &CoreArchivePlan,
    links_source: Option<&str>,
) -> Result<PathBuf> {
    let (_, library) = admit(plan.development, &plan.catalogue, &plan.piece)?;
    fs::create_dir_all(out)?;
    let (cargo, args) = archive_command(out, plan, links_source)?;
    run_archive(cargo, &args, library)
}

fn archive_command(
    out: &Path,
    plan: &CoreArchivePlan,
    links_source: Option<&str>,
) -> Result<(Command, Vec<String>)> {
    let generated = links_source
        .map(|source| core_links(out, source))
        .transpose()?;
    let directory = core_directory(out, plan.tier2);
    let mut args = core_archive_recipe(archive_path(&directory)?, plan, generated.as_deref())?;
    let mut cargo = catalogue::device_cargo(&root(), &directory, &mut args)?;
    if let Some(store) = &plan.mac_store {
        if let Some(package) = &plan.mac_store_package {
            package.link(out, plan, &mut cargo, &mut args)?;
        }
        cargo
            .env("EXACT_MAC_STORE", store)
            .env("EXACT_MAC_STORE_SOURCES", plan.mac_store_sources.join("\n"));
    }
    if let Some(deploy) = &plan.deployment_target {
        cargo.env("MACOSX_DEPLOYMENT_TARGET", deploy);
    }
    Ok((cargo, args))
}

pub(super) fn run_archive(cargo: Command, args: &[String], library: &str) -> Result<PathBuf> {
    let messages = catalogue::run_recipe_command(&root(), cargo, "cargo", args)?;
    artifact_archive(&messages, library)
        .ok_or_else(|| Failure::Internal(format!("Cargo reported no {library} archive")))
}

// Escapes can hide a matching name or reason from the plain-text filter.
pub(super) fn artifacts<'a>(
    messages: &'a str,
    needle: &'a str,
) -> impl Iterator<Item = serde_json::Value> + 'a {
    messages
        .lines()
        .filter(move |line| {
            line.contains('\\') || line.contains(needle) && line.contains("\"compiler-artifact\"")
        })
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|row| row["reason"] == "compiler-artifact")
}

pub(super) fn archives<'a>(
    messages: &'a str,
    library: &'a str,
) -> impl Iterator<Item = PathBuf> + 'a {
    artifacts(messages, library)
        .filter(move |row| row["target"]["name"] == library)
        .filter_map(static_archive)
}

pub(super) fn static_archive(row: serde_json::Value) -> Option<PathBuf> {
    row["filenames"]
        .as_array()?
        .iter()
        .filter_map(|path| path.as_str())
        .map(Path::new)
        .find(|path| path.extension().is_some_and(|ext| ext == "a"))
        .map(Path::to_path_buf)
}

/// The chosen static library, where Cargo's own messages say it wrote it.
pub(super) fn artifact_archive(messages: &str, library: &str) -> Option<PathBuf> {
    archives(messages, library).last()
}

#[cfg(test)]
#[path = "core_product_tests.rs"]
mod tests;
#[cfg(test)]
pub(super) use tests::command;

#[cfg(test)]
#[path = "menu_hooks_tests.rs"]
mod menu_hooks_tests;

#[cfg(test)]
#[path = "orientationlock_tests.rs"]
mod orientationlock_tests;

#[cfg(test)]
#[path = "audio_tests.rs"]
mod audio_tests;

#[cfg(test)]
#[path = "hatches_tests.rs"]
mod hatches_tests;
