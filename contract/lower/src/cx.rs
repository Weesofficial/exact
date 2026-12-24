//! Per-compilation context for `contract-lower` (`LLP 1243.003` D1, `P12`).
//!
//! Replaces the crate's former thread-local compiler state (`icons`, `native_typed`, `scale`,
//! `control_roles`, `var_tokens`, `theme`, `theme/packages`, `theme/retained`, `theme/rows`) with
//! explicit per-lowering state owned by [`crate::Lowerer`] and threaded into helper checks.

use crate::icons::{Resolved as ResolvedIcon, Target as IconTarget};
use crate::native_typed::DeclaredView;
use crate::params::ParamToken;
use crate::theme::retained::DesignScan;
use crate::theme::rows::{Left, Row};
use crate::var_tokens::Noted as NotedDesign;
use contract_syntax::Span;
use exact_forma as forma;
use exact_kernel_style::{StyleId, StyleProps, StyleValue, StyleValueError};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Early-stop mode for the design server's retention and write-check builds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopMode {
    /// Stop once the design's retention and synthetic candidates are known.
    RetentionOnly,
    /// Stop before the view's first element, and after the first refusal.
    BeforeView,
    /// Stop after the first refusal anywhere in lowering.
    FirstRefusal,
}

/// Optional controls passed into a lowering run (`LLP 1243.003` D1).
#[derive(Clone, Default)]
pub struct LowerOptions {
    /// True only for an explicit Android publication or check.
    pub android_target: bool,
    /// True only for an explicit iOS publication or check.
    pub ios_target: bool,
    /// Admit web-only handlers during a web build or language check.
    pub web_target: bool,
    /// Recheck named paths after expansion for opted-in web tables.
    pub reserve_literals: bool,
    /// Declared package views for this compilation, keyed by tag.
    pub declared_views: BTreeMap<String, DeclaredView>,
    /// Optional early-stop mode for design-server builds.
    pub stop: Option<StopMode>,
    /// Whether to compute and capture the reusable design scan, literal rows, and retention.
    pub keep_design_scan: bool,
    /// Previously validated design scan offered for reuse.
    pub offered_design_scan: Option<DesignScan>,
    /// Collect SVG lookups for a live preview, including unsuccessful reads.
    pub observe_icon_paths: bool,
    /// Capture the per-component framing admission census (`LLP 1191` S4a, `LLP 1243.002` D4).
    pub capture_framing_census: bool,
    /// Record target selection and asset reads ([`LowerCapture::reads`]).
    pub record_reads: bool,
}

/// Lowering outputs requested by design tools and live previews.
#[derive(Clone, Default)]
pub struct LowerCapture {
    /// Authored SVG paths, before following links.
    pub icon_paths: Vec<PathBuf>,
    /// The last design's view retention and native-param roots (D7).
    pub retention: Option<forma::Retention>,
    /// Synthetic token expressions before dropping those that do not fold.
    pub synthetic_candidates: Vec<(String, bool)>,
    /// Literal and typed style rows for `theme::rows::check`.
    pub rows: Vec<Row>,
    /// Token uses left to the build by `rows`.
    pub left: Left,
    /// Reusable design scan for subsequent checks of the same expansion.
    pub design_scan: Option<DesignScan>,
    /// Opt-in framing admission census when requested via [`LowerOptions::capture_framing_census`].
    pub framing_census: Option<crate::FramingCensus>,
    /// Files and targets consulted by this run, when requested.
    pub reads: Option<LowerReads>,
    /// The task of each `timer_delays` row of the plan, in order.
    pub delays: Vec<contract_syntax::Task>,
}

/// Inputs read during lowering, after source and manifest loading.
#[derive(Clone, Default)]
pub struct LowerReads {
    pub(crate) targets: Vec<IconTarget>,
    pub(crate) assets: Vec<AssetRead>,
}

#[derive(Clone)]
pub(crate) enum AssetRead {
    /// An app SVG can be missing when the host supplies it at run time.
    Svg(PathBuf, Option<[u8; 32]>),
    PackageIcon {
        path: PathBuf,
        root: PathBuf,
        digest: [u8; 32],
    },
    /// Fonts and sounds must still resolve to the file admitted under the app root.
    Local {
        path: PathBuf,
        resolved: PathBuf,
        digest: [u8; 32],
    },
}

pub(crate) fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

impl LowerReads {
    /// A framing census needs a fresh lowering pass for each report.
    pub fn reusable(&self, root: Option<&Path>, manifest: Option<&serde_json::Value>) -> bool {
        !crate::components_census::env_enabled()
            && self.targets == crate::icons::targets(root, manifest)
            && self.assets.iter().all(|asset| match asset {
                AssetRead::Svg(path, expected) => {
                    std::fs::read(path).ok().as_deref().map(digest) == *expected
                }
                AssetRead::PackageIcon {
                    path,
                    root,
                    digest: expected,
                } => crate::icons::read_confined(path, root)
                    .is_ok_and(|bytes| digest(&bytes) == *expected),
                AssetRead::Local {
                    path,
                    resolved,
                    digest: expected,
                } => {
                    path.canonicalize().is_ok_and(|now| now == *resolved)
                        && std::fs::read(resolved).is_ok_and(|bytes| digest(&bytes) == *expected)
                }
            })
    }
}

/// Per-compilation design/theme/icon/view state threaded explicitly through lowering and checks.
#[derive(Default)]
pub(crate) struct LowerCx {
    pub android_target: bool,
    pub ios_target: bool,
    pub web_target: bool,
    pub native_scene: bool,
    pub reserve_literals: bool,
    pub style_cache: std::cell::RefCell<StyleValidationCache>,
    /// Resolved icons for this design, and the targets the app ships.
    pub icons: Vec<ResolvedIcon>,
    pub icon_paths: Option<Vec<PathBuf>>,
    /// The files lowering read ([`LowerCapture::reads`]), when recorded.
    pub reads: Option<LowerReads>,
    /// Shipped targets for the app being lowered.
    pub targets: Vec<IconTarget>,
    /// Icons named by literal sources, and whether any `symbol:` source was computed.
    pub icons_used: Vec<String>,
    pub icons_computed: bool,
    /// Icons declared in the design that were refused.
    pub icons_refused: Vec<String>,
    /// Package views declared for this build, by tag.
    pub declared_views: BTreeMap<String, DeclaredView>,
    /// Every token name declared by the design (prevents base-scale lookup shadowing).
    pub scale_declared: Vec<String>,
    /// Source ids of merged package designs, indexed by band.
    pub package_sources: Vec<u32>,
    /// White's lowest contrast over `AccentColor`, and whether it falls in dark mode.
    pub accent_ink: Option<(f64, bool)>,
    /// Design snapshot for lazy `var()` token checking on carried props.
    pub var_design: Option<NotedDesign>,
    /// Roles overridden by this design (`AccentColor`, `placeholder`, …) with their spans.
    pub roles: Vec<(String, Span)>,
    /// Axes declared by this design, each with its values.
    pub axes: Vec<(String, Vec<String>)>,
    /// Synthetic token candidates collected before folding.
    pub candidates: Vec<(String, bool)>,
    /// Synthetic color literals already refused for missing tokens.
    pub refused_colors: std::collections::BTreeSet<Span>,
    /// Length, number, and other non-color tokens with distinct tuple values.
    pub measures: Vec<(String, forma::Kind, Vec<String>)>,
    /// View retention and native-param roots.
    pub retention: Option<forma::Retention>,
    /// Duration and easing tokens (`name`, `value`).
    pub motion: Vec<(String, String)>,
    /// Kinded component params as tokens.
    pub params: Vec<ParamToken>,
    /// Every component param (including bad kinds) for error display rewriting.
    pub shown: Vec<ParamToken>,
    /// Early-stop mode for design-server builds.
    pub stop: Option<StopMode>,
    /// Whether design-scan reuse and row capture are enabled.
    pub keep_design_scan: bool,
    /// Offered/captured design scan.
    pub design_scan: Option<DesignScan>,
    /// Captured grouped style rows.
    pub rows: Vec<Row>,
    /// Token uses left to the build by `rows`.
    pub left: Left,
    /// Whether to retain the opt-in framing admission census on [`LowerCapture`].
    pub capture_framing_census: bool,
    /// Collected opt-in framing admission census, populated only when requested.
    pub framing_census: Option<crate::FramingCensus>,
    /// [`LowerCapture::delays`].
    pub delays: Vec<contract_syntax::Task>,
}

impl LowerCx {
    /// Build a fresh compilation context from `options`.
    pub(crate) fn from_options(options: LowerOptions) -> Self {
        Self {
            android_target: options.android_target,
            ios_target: options.ios_target,
            web_target: options.web_target,
            reserve_literals: options.reserve_literals,
            icon_paths: options.observe_icon_paths.then(Vec::new),
            reads: options.record_reads.then(LowerReads::default),
            declared_views: options.declared_views,
            stop: options.stop,
            keep_design_scan: options.keep_design_scan,
            design_scan: options.offered_design_scan,
            capture_framing_census: options.capture_framing_census,
            ..Self::default()
        }
    }

    /// Whether lowering stops once design retention and synthetic candidates are known.
    pub(crate) fn stops_at_retention(&self) -> bool {
        self.stop == Some(StopMode::RetentionOnly)
    }

    /// Whether lowering stops after its first refusal.
    pub(crate) fn stops_at_refusal(&self) -> bool {
        matches!(
            self.stop,
            Some(StopMode::BeforeView | StopMode::FirstRefusal)
        )
    }

    /// Whether lowering stops before the view's first element.
    pub(crate) fn stops_before_view(&self) -> bool {
        self.stop == Some(StopMode::BeforeView)
    }

    /// Drain design-server outputs into a [`LowerCapture`].
    pub(crate) fn take_capture(&mut self) -> LowerCapture {
        LowerCapture {
            icon_paths: self.icon_paths.take().unwrap_or_default(),
            reads: self.reads.take(),
            retention: self.retention.take(),
            synthetic_candidates: std::mem::take(&mut self.candidates),
            rows: std::mem::take(&mut self.rows),
            left: std::mem::take(&mut self.left),
            design_scan: self.design_scan.take(),
            framing_census: self.framing_census.take(),
            delays: std::mem::take(&mut self.delays),
        }
    }
}

/// Only the kernel's row grammar is independent of the node's fonts and scope.
#[derive(Default)]
pub(crate) struct StyleValidationCache {
    probe: Option<StyleProps>,
    numbers: HashSet<(StyleId, u64)>,
    strings: HashMap<StyleId, HashSet<Box<str>>>,
}

impl StyleValidationCache {
    pub(crate) fn check(
        &mut self,
        row: StyleId,
        value: &StyleValue,
    ) -> Result<(), StyleValueError> {
        let probe = self.probe.get_or_insert_with(|| {
            exact_kernel_style::style::link_backdrop_filter();
            exact_kernel_style::style::link_segments();
            exact_kernel_style::style::link_wide_colors();
            exact_kernel_style::timeline::link();
            StyleProps::default()
        });
        match value {
            StyleValue::Number(n) => {
                let key = (row, n.to_bits());
                if !self.numbers.contains(&key) {
                    probe.set_dynamic(row, value)?;
                    self.numbers.insert(key);
                }
            }
            StyleValue::Text(text) => {
                let valid = self.strings.entry(row).or_default();
                if !valid.contains(text.as_ref()) {
                    probe.set_dynamic(row, value)?;
                    valid.insert(text.as_ref().into());
                }
            }
            _ => probe.set_dynamic(row, value)?,
        }
        Ok(())
    }
}
