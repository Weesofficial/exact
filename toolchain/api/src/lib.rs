//! Content-addressed web toolchain records (LLP 1172.025 A1).
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf};

pub mod android_sdk;
pub mod cohort;
pub mod macho;
pub mod release_matrix;
pub mod rust_src;
pub use cohort::{
    plan_exact_update, plan_per_cohort_ota, CodemodEdit, CohortBuildPlan, CohortReceipt,
    CohortRefusal, ManualStep, UpdatePlan,
};
pub use release_matrix::{
    generate_privacy_manifest, plan_host_target, plan_ios_build_mode, DistributionProfile,
    HostBuildMode, HostEnvironment, OsSupportPolicy, ReleasePlatform, StabilityRow,
    StabilityStatus, BETA_OS_SUPPORT_POLICY, STABILITY_INVENTORY,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    LinuxX64,
    LinuxArm64,
    MacArm64,
    WindowsX64,
    WindowsArm64,
}
impl Target {
    pub const ALL: [Self; 5] = [
        Self::LinuxX64,
        Self::LinuxArm64,
        Self::MacArm64,
        Self::WindowsX64,
        Self::WindowsArm64,
    ];

    pub fn windows(tag: &str) -> bool {
        [Self::WindowsX64.tag(), Self::WindowsArm64.tag()].contains(&tag)
    }

    pub const fn tag(self) -> &'static str {
        match self {
            Self::LinuxX64 => "x86_64-unknown-linux-gnu",
            Self::LinuxArm64 => "aarch64-unknown-linux-gnu",
            Self::MacArm64 => "aarch64-apple-darwin",
            Self::WindowsX64 => "x86_64-pc-windows-msvc",
            Self::WindowsArm64 => "aarch64-pc-windows-msvc",
        }
    }

    pub fn parse(tag: &str) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|target| target.tag() == tag)
            .ok_or_else(|| {
                Refusal::new(
                    "toolchain.manifest-mismatch",
                    format!("unknown target {tag:?}"),
                )
            })
    }
}

/// Artifact target recorded inside a component archive manifest (LLP 1242 D1).
/// Developer-host binaries use `Host(Target)`; target-neutral mobile and shared
/// parts use their own platform triple or `"any"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArtifactTarget {
    Host(Target),
    IosArm64,
    IosSimArm64,
    AndroidArm64,
    Any,
}
impl ArtifactTarget {
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Host(target) => target.tag(),
            Self::IosArm64 => "aarch64-apple-ios",
            Self::IosSimArm64 => "aarch64-apple-ios-sim",
            Self::AndroidArm64 => "aarch64-linux-android",
            Self::Any => "any",
        }
    }

    pub fn parse(tag: &str) -> Result<Self> {
        if let Ok(host) = Target::parse(tag) {
            return Ok(Self::Host(host));
        }
        match tag {
            "aarch64-apple-ios" => Ok(Self::IosArm64),
            "aarch64-apple-ios-sim" => Ok(Self::IosSimArm64),
            "aarch64-linux-android" => Ok(Self::AndroidArm64),
            "any" => Ok(Self::Any),
            _ => Err(Refusal::new(
                "toolchain.manifest-mismatch",
                format!("unknown target {tag:?}"),
            )),
        }
    }
}

// The static Linux bootstrap and the GNU core use the same pack tag.
pub const TARGET: &str = if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Target::LinuxX64.tag()
} else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
    Target::LinuxArm64.tag()
} else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    Target::MacArm64.tag()
} else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
    Target::WindowsX64.tag()
} else if cfg!(all(target_os = "windows", target_arch = "aarch64")) {
    Target::WindowsArm64.tag()
} else {
    ""
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct File {
    pub sha256: String,
    pub bytes: u64,
    pub executable: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub version: u32,
    pub commit: String,
    pub target: String,
    pub files: BTreeMap<String, File>,
    pub component: Component,
    pub parts: BTreeMap<String, Part>,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Component {
    Core,
    Javascript,
    Typescript,
    Browser,
    WebMotion,
    WebBake,
    IosHost,
    IosDevHost,
    IosSimHost,
    AndroidHost,
    AndroidBuilder,
    MacosHost,
    GameEngine,
    ManagedRust,
    DebugSymbols,
}
impl Component {
    pub fn from_part_name(name: &str) -> Option<Self> {
        use serde::de::value::{Error, StrDeserializer};
        Self::deserialize(StrDeserializer::<Error>::new(name)).ok()
    }

    pub fn validate_pack_target(self, target: &str) -> Result<ArtifactTarget> {
        let parsed = ArtifactTarget::parse(target)?;
        let valid = match self {
            Self::AndroidBuilder | Self::Typescript => matches!(parsed, ArtifactTarget::Host(_)),
            Self::MacosHost => parsed == ArtifactTarget::Host(Target::MacArm64),
            Self::Core | Self::Javascript | Self::WebBake | Self::ManagedRust => {
                matches!(parsed, ArtifactTarget::Host(_))
            }
            Self::IosHost | Self::IosDevHost => parsed == ArtifactTarget::IosArm64,
            Self::IosSimHost => parsed == ArtifactTarget::IosSimArm64,
            Self::AndroidHost => parsed == ArtifactTarget::AndroidArm64,
            Self::WebMotion | Self::GameEngine | Self::DebugSymbols => {
                parsed == ArtifactTarget::Any
            }
            Self::Browser => matches!(parsed, ArtifactTarget::Any | ArtifactTarget::Host(_)),
        };
        if !valid {
            return Err(Refusal::with_remedy(
                "toolchain.manifest-mismatch",
                format!("component {self:?} does not admit target {target:?}"),
                "pack each component with its declared developer-host or platform target",
            ));
        }
        Ok(parsed)
    }

    pub fn accepts_host_target(self, archive_target: &str, host_target: &str) -> Result<()> {
        let host = Target::parse(host_target)?;
        let parsed = self.validate_pack_target(archive_target)?;
        let allowed = match self {
            Self::AndroidBuilder | Self::MacosHost | Self::Typescript => {
                parsed == ArtifactTarget::Host(host)
            }
            Self::Core | Self::Javascript | Self::WebBake | Self::ManagedRust => {
                parsed == ArtifactTarget::Host(host)
            }
            Self::Browser => parsed == ArtifactTarget::Any || parsed == ArtifactTarget::Host(host),
            Self::IosHost | Self::IosDevHost => parsed == ArtifactTarget::IosArm64,
            Self::IosSimHost => parsed == ArtifactTarget::IosSimArm64,
            Self::AndroidHost => parsed == ArtifactTarget::AndroidArm64,
            Self::WebMotion | Self::GameEngine | Self::DebugSymbols => {
                parsed == ArtifactTarget::Any
            }
        };
        if !allowed {
            return Err(Refusal::with_remedy(
                "toolchain.manifest-mismatch",
                format!(
                    "archive target {archive_target} differs from bootstrap target {host_target}"
                ),
                "run the bootstrap built for the pack's target or pin a pack built for this host",
            ));
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub sha256: String,
    pub archive_bytes: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    Hostless,
    WebBuild,
    WebTypescript,
    WebMotion,
    WebBake,
    Browser,
    IosDeviceStamp,
    IosSimStamp,
    AndroidBuild,
    MacosBuild,
}
#[derive(Clone, Debug)]
pub struct Pack {
    pub directory: PathBuf,
    pub commit: String,
    pub target: String,
    pub origin: PathBuf,
}
#[derive(Clone, Debug)]
pub struct Fetch {
    pub hash: String,
    pub origin: String,
    pub cache: PathBuf,
    pub target: String,
}
#[derive(Clone, Debug, Serialize)]
pub struct Packed {
    pub hash: String,
    pub raw_bytes: u64,
    pub archive_bytes: u64,
    pub files: BTreeMap<String, (u64, u64)>,
}
#[derive(Clone, Debug, Serialize)]
pub struct Installed {
    pub directory: PathBuf,
    pub fetched_bytes: u64,
}
#[derive(Debug)]
pub struct Refusal {
    pub code: &'static str,
    pub reason: String,
    /// What clears it, where the refusal knows; one without is given the general remedy.
    pub remedy: Option<String>,
}
impl Refusal {
    pub fn new(code: &'static str, reason: impl ToString) -> Self {
        let (reason, remedy) = (reason.to_string(), None);
        Self {
            code,
            reason,
            remedy,
        }
    }

    pub fn with_remedy(code: &'static str, reason: impl ToString, remedy: impl ToString) -> Self {
        Self {
            code,
            reason: reason.to_string(),
            remedy: Some(remedy.to_string()),
        }
    }
}
impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let general = "repair the input or refetch the pinned archive";
        let remedy = self.remedy.as_deref().unwrap_or(general);
        write!(f, "{}: {}; {remedy}", self.code, self.reason)
    }
}
impl std::error::Error for Refusal {}
pub type Result<T> = std::result::Result<T, Refusal>;

pub fn invalid_payload(path: &str, detail: impl std::fmt::Display, fix: &'static str) -> Refusal {
    Refusal::with_remedy(
        "toolchain.payload-invalid",
        format!("{path}: {detail}"),
        fix,
    )
}

/// The signed directory stream pointer (LLP 1172.025.001).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ReleaseHead {
    pub sequence: u64,
    pub signed_at: u64,
    pub target: String,
    pub commit: String,
    pub record_sha256: String,
    pub core_sha256: String,
    pub signature: String,
}

/// The floor persisted in the same app manifest write as its toolchain pin.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ReleaseReceipt {
    pub sequence: u64,
    pub head_sha256: String,
    pub signed_at: u64,
}
