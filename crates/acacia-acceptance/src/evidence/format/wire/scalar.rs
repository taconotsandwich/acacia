use std::{
    fmt,
    path::{Component, Path},
    time::Duration,
};

use acacia_validation::EvidenceDigest;
use serde::{Deserialize, Serialize};

use crate::{
    AcceptanceEnvironment, AutomationMode, ClockControl, FixedTimestep, PlatformTarget,
    RandomnessControl, ScenarioAdapter, ScenarioCapability, ScenarioReviewStatus,
};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum WireAutomationMode {
    Automated,
    Manual,
}

impl From<AutomationMode> for WireAutomationMode {
    fn from(value: AutomationMode) -> Self {
        match value {
            AutomationMode::Automated => Self::Automated,
            AutomationMode::Manual => Self::Manual,
        }
    }
}

impl WireAutomationMode {
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Automated => "automated",
            Self::Manual => "manual",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum WireEnvironment {
    Headless,
    Editor,
    Gpu,
    Managed,
    Network,
    Platform,
}

impl From<AcceptanceEnvironment> for WireEnvironment {
    fn from(value: AcceptanceEnvironment) -> Self {
        match value {
            AcceptanceEnvironment::Headless => Self::Headless,
            AcceptanceEnvironment::Editor => Self::Editor,
            AcceptanceEnvironment::Gpu => Self::Gpu,
            AcceptanceEnvironment::Managed => Self::Managed,
            AcceptanceEnvironment::Network => Self::Network,
            AcceptanceEnvironment::Platform => Self::Platform,
        }
    }
}

impl WireEnvironment {
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Headless => "headless",
            Self::Editor => "editor",
            Self::Gpu => "gpu",
            Self::Managed => "managed",
            Self::Network => "network",
            Self::Platform => "platform",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum WirePlatformTarget {
    AndroidArm64,
    WebWasm32,
    Windows,
    Ios,
    Android,
}

impl From<PlatformTarget> for WirePlatformTarget {
    fn from(value: PlatformTarget) -> Self {
        match value {
            PlatformTarget::AndroidArm64 => Self::AndroidArm64,
            PlatformTarget::WebWasm32 => Self::WebWasm32,
            PlatformTarget::Windows => Self::Windows,
            PlatformTarget::Ios => Self::Ios,
            PlatformTarget::Android => Self::Android,
        }
    }
}

impl WirePlatformTarget {
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::AndroidArm64 => "android-arm64",
            Self::WebWasm32 => "web-wasm32",
            Self::Windows => "windows",
            Self::Ios => "ios",
            Self::Android => "android",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WireTarget {
    pub(super) automation: WireAutomationMode,
    pub(super) environment: WireEnvironment,
    pub(super) platform_target: Option<WirePlatformTarget>,
}

impl WireTarget {
    pub(super) fn new(
        automation: AutomationMode,
        environment: AcceptanceEnvironment,
        platform_target: Option<PlatformTarget>,
    ) -> Self {
        Self {
            automation: automation.into(),
            environment: environment.into(),
            platform_target: platform_target.map(Into::into),
        }
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        let is_platform = self.environment == WireEnvironment::Platform;
        if is_platform != self.platform_target.is_some() {
            return Err(
                "platform target must be present exactly for the platform environment".to_owned(),
            );
        }
        Ok(())
    }

    pub(super) fn to_domain(self) -> crate::ExecutionTarget {
        let automation = match self.automation {
            WireAutomationMode::Automated => AutomationMode::Automated,
            WireAutomationMode::Manual => AutomationMode::Manual,
        };
        let environment = match self.environment {
            WireEnvironment::Headless => AcceptanceEnvironment::Headless,
            WireEnvironment::Editor => AcceptanceEnvironment::Editor,
            WireEnvironment::Gpu => AcceptanceEnvironment::Gpu,
            WireEnvironment::Managed => AcceptanceEnvironment::Managed,
            WireEnvironment::Network => AcceptanceEnvironment::Network,
            WireEnvironment::Platform => AcceptanceEnvironment::Platform,
        };
        match self.platform_target {
            Some(target) => crate::ExecutionTarget::for_platform(
                automation,
                match target {
                    WirePlatformTarget::AndroidArm64 => PlatformTarget::AndroidArm64,
                    WirePlatformTarget::WebWasm32 => PlatformTarget::WebWasm32,
                    WirePlatformTarget::Windows => PlatformTarget::Windows,
                    WirePlatformTarget::Ios => PlatformTarget::Ios,
                    WirePlatformTarget::Android => PlatformTarget::Android,
                },
            ),
            None => crate::ExecutionTarget::new(automation, environment),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum WireReviewStatus {
    Approved,
    Disputed,
}

impl From<ScenarioReviewStatus> for WireReviewStatus {
    fn from(value: ScenarioReviewStatus) -> Self {
        match value {
            ScenarioReviewStatus::Approved => Self::Approved,
            ScenarioReviewStatus::Disputed => Self::Disputed,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum WireAdapter {
    RuntimePlay,
    NavigationQuery,
    PersistenceStore,
    InputFrame,
    SemanticUi,
    AssetServer,
    EditorSession,
    EditorNdjsonProcess,
    EditorUi,
    ImportProcess,
    CargoProcess,
    CliProcess,
    Loopback,
    ManagedCoreclr,
    ManagedNativeaot,
    GpuReadback,
    PlatformBuild,
}

impl From<ScenarioAdapter> for WireAdapter {
    fn from(value: ScenarioAdapter) -> Self {
        match value {
            ScenarioAdapter::RuntimePlay => Self::RuntimePlay,
            ScenarioAdapter::NavigationQuery => Self::NavigationQuery,
            ScenarioAdapter::PersistenceStore => Self::PersistenceStore,
            ScenarioAdapter::InputFrame => Self::InputFrame,
            ScenarioAdapter::SemanticUi => Self::SemanticUi,
            ScenarioAdapter::AssetServer => Self::AssetServer,
            ScenarioAdapter::EditorSession => Self::EditorSession,
            ScenarioAdapter::EditorNdjsonProcess => Self::EditorNdjsonProcess,
            ScenarioAdapter::EditorUi => Self::EditorUi,
            ScenarioAdapter::ImportProcess => Self::ImportProcess,
            ScenarioAdapter::CargoProcess => Self::CargoProcess,
            ScenarioAdapter::CliProcess => Self::CliProcess,
            ScenarioAdapter::Loopback => Self::Loopback,
            ScenarioAdapter::ManagedCoreclr => Self::ManagedCoreclr,
            ScenarioAdapter::ManagedNativeaot => Self::ManagedNativeaot,
            ScenarioAdapter::GpuReadback => Self::GpuReadback,
            ScenarioAdapter::PlatformBuild => Self::PlatformBuild,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum WireCapability {
    Gpu,
    UnixEditorHost,
    CompleteDescendantContainment,
    NativeFfi,
    Dotnet,
    Nativeaot,
    AndroidToolchain,
    WebToolchain,
    BareToolchain,
    TargetDevice,
}

impl From<ScenarioCapability> for WireCapability {
    fn from(value: ScenarioCapability) -> Self {
        match value {
            ScenarioCapability::Gpu => Self::Gpu,
            ScenarioCapability::UnixEditorHost => Self::UnixEditorHost,
            ScenarioCapability::CompleteDescendantContainment => {
                Self::CompleteDescendantContainment
            }
            ScenarioCapability::NativeFfi => Self::NativeFfi,
            ScenarioCapability::Dotnet => Self::Dotnet,
            ScenarioCapability::Nativeaot => Self::Nativeaot,
            ScenarioCapability::AndroidToolchain => Self::AndroidToolchain,
            ScenarioCapability::WebToolchain => Self::WebToolchain,
            ScenarioCapability::BareToolchain => Self::BareToolchain,
            ScenarioCapability::TargetDevice => Self::TargetDevice,
        }
    }
}

impl WireCapability {
    pub(super) const fn to_domain(self) -> ScenarioCapability {
        match self {
            Self::Gpu => ScenarioCapability::Gpu,
            Self::UnixEditorHost => ScenarioCapability::UnixEditorHost,
            Self::CompleteDescendantContainment => {
                ScenarioCapability::CompleteDescendantContainment
            }
            Self::NativeFfi => ScenarioCapability::NativeFfi,
            Self::Dotnet => ScenarioCapability::Dotnet,
            Self::Nativeaot => ScenarioCapability::Nativeaot,
            Self::AndroidToolchain => ScenarioCapability::AndroidToolchain,
            Self::WebToolchain => ScenarioCapability::WebToolchain,
            Self::BareToolchain => ScenarioCapability::BareToolchain,
            Self::TargetDevice => ScenarioCapability::TargetDevice,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub(super) enum WireDeclaredClock {
    None,
    Fixed { numerator: u64, denominator: u64 },
    Wall,
}

impl From<ClockControl> for WireDeclaredClock {
    fn from(value: ClockControl) -> Self {
        match value {
            ClockControl::None => Self::None,
            ClockControl::Fixed(value) => Self::from_fixed(value),
            ClockControl::Wall => Self::Wall,
        }
    }
}

impl WireDeclaredClock {
    fn from_fixed(value: FixedTimestep) -> Self {
        Self::Fixed {
            numerator: value.numerator(),
            denominator: value.denominator(),
        }
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        let Self::Fixed {
            numerator,
            denominator,
        } = self
        else {
            return Ok(());
        };
        if *numerator == 0
            || *denominator == 0
            || greatest_common_divisor(*numerator, *denominator) != 1
        {
            return Err("fixed clock must be a positive reduced rational".to_owned());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    content = "seed",
    rename_all = "kebab-case",
    deny_unknown_fields
)]
pub(super) enum WireDeclaredRandomness {
    None,
    Seed(u64),
}

impl From<RandomnessControl> for WireDeclaredRandomness {
    fn from(value: RandomnessControl) -> Self {
        match value {
            RandomnessControl::None => Self::None,
            RandomnessControl::Seed(seed) => Self::Seed(seed),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WireDuration {
    pub(super) seconds: u64,
    pub(super) nanoseconds: u32,
}

impl WireDuration {
    pub(super) fn from_duration(value: Duration) -> Self {
        Self {
            seconds: value.as_secs(),
            nanoseconds: value.subsec_nanos(),
        }
    }

    pub(super) fn is_zero(self) -> bool {
        self.seconds == 0 && self.nanoseconds == 0
    }

    pub(super) fn validate(self) -> Result<(), String> {
        if self.nanoseconds >= 1_000_000_000 {
            return Err("duration nanoseconds must be less than one second".to_owned());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WireBytes {
    pub(super) byte_length: u64,
    pub(super) digest: EvidenceDigest,
    pub(super) base64: String,
}

impl WireBytes {
    pub(super) fn from_bytes(bytes: &[u8]) -> Self {
        Self {
            byte_length: u64::try_from(bytes.len()).expect("evidence byte length fits in u64"),
            digest: EvidenceDigest::from_bytes(bytes),
            base64: super::super::codec::encode_base64(bytes),
        }
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        let bytes =
            super::super::codec::decode_base64(&self.base64).map_err(|error| error.to_string())?;
        let actual_length =
            u64::try_from(bytes.len()).map_err(|_| "decoded byte length exceeds u64".to_owned())?;
        if actual_length != self.byte_length {
            return Err(format!(
                "declared byte length {} does not match decoded length {actual_length}",
                self.byte_length
            ));
        }
        if EvidenceDigest::from_bytes(&bytes) != self.digest {
            return Err("declared byte digest does not match decoded content".to_owned());
        }
        Ok(())
    }
}

pub(super) fn canonical_relative_path(
    path: &Path,
    field: &'static str,
) -> Result<String, WireScalarError> {
    let components = path
        .components()
        .map(|component| match component {
            Component::Normal(value) => value
                .to_str()
                .ok_or(WireScalarError::NonUtf8Path { field })
                .and_then(|value| {
                    if value.contains('\\') || value.contains(':') {
                        Err(WireScalarError::NonCanonicalPath { field })
                    } else {
                        Ok(value.to_owned())
                    }
                }),
            Component::Prefix(_)
            | Component::RootDir
            | Component::CurDir
            | Component::ParentDir => Err(WireScalarError::NonCanonicalPath { field }),
        })
        .collect::<Result<Vec<_>, _>>()?;
    if components.is_empty() {
        return Err(WireScalarError::NonCanonicalPath { field });
    }
    Ok(components.join("/"))
}

pub(super) fn utf8_path_text(path: &Path, field: &'static str) -> Result<String, WireScalarError> {
    path.to_str()
        .map(str::to_owned)
        .ok_or(WireScalarError::NonUtf8Path { field })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum WireScalarError {
    NonUtf8Path { field: &'static str },
    NonCanonicalPath { field: &'static str },
    IntegerOverflow { field: &'static str },
}

impl fmt::Display for WireScalarError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonUtf8Path { field } => {
                write!(formatter, "{field} path is not valid UTF-8")
            }
            Self::NonCanonicalPath { field } => {
                write!(
                    formatter,
                    "{field} must be a nonempty canonical relative path"
                )
            }
            Self::IntegerOverflow { field } => write!(formatter, "{field} does not fit in u64"),
        }
    }
}

impl std::error::Error for WireScalarError {}

pub(super) fn usize_u64(value: usize, field: &'static str) -> Result<u64, WireScalarError> {
    u64::try_from(value).map_err(|_| WireScalarError::IntegerOverflow { field })
}

const fn greatest_common_divisor(mut left: u64, mut right: u64) -> u64 {
    while right != 0 {
        let remainder = left % right;
        left = right;
        right = remainder;
    }
    left
}
