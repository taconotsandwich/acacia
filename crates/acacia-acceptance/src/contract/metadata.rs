use std::{collections::BTreeSet, fmt, path::PathBuf, str::FromStr};

use acacia_validation::{
    GherkinScenarioId, OracleClass, OracleIndependence, RequirementCriticality, RequirementId,
};

use super::{ScenarioCaseMetadata, ScenarioExecutionId};

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum AutomationMode {
    Automated,
    Manual,
}

impl AutomationMode {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "automated" => Some(Self::Automated),
            "manual" => Some(Self::Manual),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Automated => "automated",
            Self::Manual => "manual",
        }
    }

    #[must_use]
    pub fn tag(self) -> String {
        format!("automation:{}", self.as_str())
    }
}

impl fmt::Display for AutomationMode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for AutomationMode {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value).ok_or_else(|| {
            format!("unknown automation mode `{value}`; expected `automated` or `manual`")
        })
    }
}

/// Primary execution environment required by a scenario.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum AcceptanceEnvironment {
    Headless,
    Editor,
    Gpu,
    Managed,
    Network,
    Platform,
}

impl AcceptanceEnvironment {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "headless" => Some(Self::Headless),
            "editor" => Some(Self::Editor),
            "gpu" => Some(Self::Gpu),
            "managed" => Some(Self::Managed),
            "network" => Some(Self::Network),
            "platform" => Some(Self::Platform),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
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

impl fmt::Display for AcceptanceEnvironment {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for AcceptanceEnvironment {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value).ok_or_else(|| format!("unknown acceptance environment `{value}`"))
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum PlatformTarget {
    AndroidArm64,
    WebWasm32,
    Windows,
    Ios,
    Android,
}

impl PlatformTarget {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "android-arm64" => Some(Self::AndroidArm64),
            "web-wasm32" => Some(Self::WebWasm32),
            "windows" => Some(Self::Windows),
            "ios" => Some(Self::Ios),
            "android" => Some(Self::Android),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AndroidArm64 => "android-arm64",
            Self::WebWasm32 => "web-wasm32",
            Self::Windows => "windows",
            Self::Ios => "ios",
            Self::Android => "android",
        }
    }
}

impl fmt::Display for PlatformTarget {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for PlatformTarget {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value).ok_or_else(|| format!("unknown platform target `{value}`"))
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum RandomnessControl {
    None,
    Seed(u64),
}

impl RandomnessControl {
    pub(crate) fn parse_field(value: &str) -> Result<Self, String> {
        match value {
            "none" => Ok(Self::None),
            _ => value
                .strip_prefix("seed:")
                .ok_or_else(|| format!("expected `none` or `seed:<u64>`, found `{value}`"))
                .and_then(parse_canonical_seed)
                .map(Self::Seed),
        }
    }

    #[must_use]
    pub fn tag(self) -> String {
        match self {
            Self::None => "randomness:none".to_owned(),
            Self::Seed(seed) => format!("seed:{seed}"),
        }
    }

    #[must_use]
    pub fn evidence_field(self) -> String {
        match self {
            Self::None => "none".to_owned(),
            Self::Seed(seed) => format!("seed:{seed}"),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct FixedTimestep {
    numerator: u64,
    denominator: u64,
}

impl FixedTimestep {
    pub(crate) fn parse(value: &str) -> Result<Self, String> {
        let Some((numerator, denominator)) = value.split_once('/') else {
            return Err("expected a positive reduced rational such as `1/60`".to_owned());
        };
        if denominator.contains('/') {
            return Err("expected exactly one `/` separator".to_owned());
        }
        let numerator_value = parse_canonical_u64(numerator, "timestep numerator")?;
        let denominator_value = parse_canonical_u64(denominator, "timestep denominator")?;
        if numerator_value == 0 || denominator_value == 0 {
            return Err("timestep numerator and denominator must both be nonzero".to_owned());
        }
        if greatest_common_divisor(numerator_value, denominator_value) != 1 {
            return Err("timestep rational must be reduced to canonical form".to_owned());
        }
        Ok(Self {
            numerator: numerator_value,
            denominator: denominator_value,
        })
    }

    #[must_use]
    pub const fn numerator(self) -> u64 {
        self.numerator
    }

    #[must_use]
    pub const fn denominator(self) -> u64 {
        self.denominator
    }
}

impl fmt::Display for FixedTimestep {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}/{}", self.numerator, self.denominator)
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum ClockControl {
    None,
    Fixed(FixedTimestep),
    Wall,
}

impl ClockControl {
    #[must_use]
    pub fn tag(self) -> String {
        match self {
            Self::None => "clock:none".to_owned(),
            Self::Fixed(timestep) => format!("timestep:{timestep}"),
            Self::Wall => "clock:wall".to_owned(),
        }
    }

    pub(crate) fn parse_field(value: &str) -> Result<Self, String> {
        match value {
            "none" => Ok(Self::None),
            "wall" => Ok(Self::Wall),
            _ => value
                .strip_prefix("timestep:")
                .ok_or_else(|| {
                    format!("expected `none`, `wall`, or `timestep:<rational>`, found `{value}`")
                })
                .and_then(FixedTimestep::parse)
                .map(Self::Fixed),
        }
    }

    #[must_use]
    pub fn evidence_field(self) -> String {
        match self {
            Self::None => "none".to_owned(),
            Self::Fixed(timestep) => format!("timestep:{timestep}"),
            Self::Wall => "wall".to_owned(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum ScenarioAdapter {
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
    CliProcess,
    Loopback,
    ManagedCoreclr,
    ManagedNativeaot,
    GpuReadback,
    PlatformBuild,
}

impl ScenarioAdapter {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "runtime-play" => Some(Self::RuntimePlay),
            "navigation-query" => Some(Self::NavigationQuery),
            "persistence-store" => Some(Self::PersistenceStore),
            "input-frame" => Some(Self::InputFrame),
            "semantic-ui" => Some(Self::SemanticUi),
            "asset-server" => Some(Self::AssetServer),
            "editor-session" => Some(Self::EditorSession),
            "editor-ndjson-process" => Some(Self::EditorNdjsonProcess),
            "editor-ui" => Some(Self::EditorUi),
            "import-process" => Some(Self::ImportProcess),
            "cli-process" => Some(Self::CliProcess),
            "loopback" => Some(Self::Loopback),
            "managed-coreclr" => Some(Self::ManagedCoreclr),
            "managed-nativeaot" => Some(Self::ManagedNativeaot),
            "gpu-readback" => Some(Self::GpuReadback),
            "platform-build" => Some(Self::PlatformBuild),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RuntimePlay => "runtime-play",
            Self::NavigationQuery => "navigation-query",
            Self::PersistenceStore => "persistence-store",
            Self::InputFrame => "input-frame",
            Self::SemanticUi => "semantic-ui",
            Self::AssetServer => "asset-server",
            Self::EditorSession => "editor-session",
            Self::EditorNdjsonProcess => "editor-ndjson-process",
            Self::EditorUi => "editor-ui",
            Self::ImportProcess => "import-process",
            Self::CliProcess => "cli-process",
            Self::Loopback => "loopback",
            Self::ManagedCoreclr => "managed-coreclr",
            Self::ManagedNativeaot => "managed-nativeaot",
            Self::GpuReadback => "gpu-readback",
            Self::PlatformBuild => "platform-build",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum ScenarioCapability {
    Gpu,
    UnixEditorHost,
    CompleteDescendantContainment,
    NativeFfi,
    Dotnet,
    Nativeaot,
    AndroidToolchain,
    WebToolchain,
    TargetDevice,
}

impl ScenarioCapability {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "gpu" => Some(Self::Gpu),
            "unix-editor-host" => Some(Self::UnixEditorHost),
            "complete-descendant-containment" => Some(Self::CompleteDescendantContainment),
            "native-ffi" => Some(Self::NativeFfi),
            "dotnet" => Some(Self::Dotnet),
            "nativeaot" => Some(Self::Nativeaot),
            "android-toolchain" => Some(Self::AndroidToolchain),
            "web-toolchain" => Some(Self::WebToolchain),
            "target-device" => Some(Self::TargetDevice),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Gpu => "gpu",
            Self::UnixEditorHost => "unix-editor-host",
            Self::CompleteDescendantContainment => "complete-descendant-containment",
            Self::NativeFfi => "native-ffi",
            Self::Dotnet => "dotnet",
            Self::Nativeaot => "nativeaot",
            Self::AndroidToolchain => "android-toolchain",
            Self::WebToolchain => "web-toolchain",
            Self::TargetDevice => "target-device",
        }
    }
}

pub(crate) fn platform_binding_violations(
    environment: AcceptanceEnvironment,
    platform_target: Option<PlatformTarget>,
    adapters: &BTreeSet<ScenarioAdapter>,
    capabilities: &BTreeSet<ScenarioCapability>,
) -> Vec<String> {
    let mut violations = Vec::new();
    if environment != AcceptanceEnvironment::Platform && platform_target.is_some() {
        violations
            .push("`@target:` metadata is forbidden outside `@environment:platform`".to_owned());
    }
    if environment == AcceptanceEnvironment::Platform && platform_target.is_none() {
        violations
            .push("`@environment:platform` requires exactly one canonical `@target:`".to_owned());
    }
    let target_required = adapters.contains(&ScenarioAdapter::PlatformBuild)
        || capabilities.contains(&ScenarioCapability::AndroidToolchain)
        || capabilities.contains(&ScenarioCapability::WebToolchain)
        || capabilities.contains(&ScenarioCapability::TargetDevice);
    if target_required && platform_target.is_none() {
        violations.push(
            "platform build, toolchain, and target-device execution requires an exact \
             `@target:<canonical-value>`"
                .to_owned(),
        );
    }
    if capabilities.contains(&ScenarioCapability::AndroidToolchain)
        && platform_target != Some(PlatformTarget::AndroidArm64)
    {
        violations
            .push("`@capability:android-toolchain` requires `@target:android-arm64`".to_owned());
    }
    if capabilities.contains(&ScenarioCapability::WebToolchain)
        && platform_target != Some(PlatformTarget::WebWasm32)
    {
        violations.push("`@capability:web-toolchain` requires `@target:web-wasm32`".to_owned());
    }
    if capabilities.contains(&ScenarioCapability::TargetDevice)
        && !matches!(
            platform_target,
            Some(PlatformTarget::Windows | PlatformTarget::Ios | PlatformTarget::Android)
        )
    {
        violations.push(
            "`@capability:target-device` requires `@target:windows`, `@target:ios`, or \
             `@target:android`"
                .to_owned(),
        );
    }
    let required = required_adapter_capabilities(adapters, platform_target);
    let optional = optional_adapter_capabilities(adapters, platform_target);
    let missing = required
        .difference(capabilities)
        .map(|capability| capability.as_str())
        .collect::<Vec<_>>();
    let unexpected = capabilities
        .iter()
        .filter(|capability| !required.contains(capability) && !optional.contains(capability))
        .map(|capability| capability.as_str())
        .collect::<Vec<_>>();
    if !missing.is_empty() || !unexpected.is_empty() {
        violations.push(format!(
            "scenario capability set does not match its closed adapter/target binding; \
             missing={missing:?}, unexpected={unexpected:?}"
        ));
    }
    violations
}

fn required_adapter_capabilities(
    adapters: &BTreeSet<ScenarioAdapter>,
    platform_target: Option<PlatformTarget>,
) -> BTreeSet<ScenarioCapability> {
    let mut required = BTreeSet::new();
    if adapters.contains(&ScenarioAdapter::GpuReadback) {
        required.insert(ScenarioCapability::Gpu);
    }
    if adapters.iter().any(|adapter| {
        matches!(
            adapter,
            ScenarioAdapter::EditorNdjsonProcess
                | ScenarioAdapter::ImportProcess
                | ScenarioAdapter::CliProcess
                | ScenarioAdapter::ManagedCoreclr
                | ScenarioAdapter::ManagedNativeaot
                | ScenarioAdapter::GpuReadback
                | ScenarioAdapter::PlatformBuild
        )
    }) {
        required.insert(ScenarioCapability::CompleteDescendantContainment);
    }
    if adapters.iter().any(|adapter| {
        matches!(
            adapter,
            ScenarioAdapter::EditorSession
                | ScenarioAdapter::EditorNdjsonProcess
                | ScenarioAdapter::EditorUi
        )
    }) {
        required.insert(ScenarioCapability::UnixEditorHost);
    }
    if adapters.contains(&ScenarioAdapter::ManagedCoreclr) {
        required.extend([ScenarioCapability::NativeFfi, ScenarioCapability::Dotnet]);
    }
    if adapters.contains(&ScenarioAdapter::ManagedNativeaot) {
        required.extend([ScenarioCapability::NativeFfi, ScenarioCapability::Nativeaot]);
    }
    if adapters.contains(&ScenarioAdapter::PlatformBuild) {
        match platform_target {
            Some(PlatformTarget::AndroidArm64) => {
                required.insert(ScenarioCapability::AndroidToolchain);
            }
            Some(PlatformTarget::WebWasm32) => {
                required.insert(ScenarioCapability::WebToolchain);
            }
            Some(PlatformTarget::Windows | PlatformTarget::Ios | PlatformTarget::Android)
            | None => {}
        }
    }
    required
}

fn optional_adapter_capabilities(
    adapters: &BTreeSet<ScenarioAdapter>,
    platform_target: Option<PlatformTarget>,
) -> BTreeSet<ScenarioCapability> {
    let mut optional = BTreeSet::new();
    if adapters.iter().any(|adapter| {
        matches!(
            adapter,
            ScenarioAdapter::RuntimePlay | ScenarioAdapter::EditorUi
        )
    }) {
        optional.insert(ScenarioCapability::CompleteDescendantContainment);
    }
    if adapters.contains(&ScenarioAdapter::RuntimePlay) {
        optional.insert(ScenarioCapability::NativeFfi);
    }
    if adapters.contains(&ScenarioAdapter::ImportProcess) {
        optional.insert(ScenarioCapability::UnixEditorHost);
    }
    if adapters.contains(&ScenarioAdapter::PlatformBuild)
        && matches!(
            platform_target,
            Some(PlatformTarget::Windows | PlatformTarget::Ios | PlatformTarget::Android)
        )
    {
        optional.insert(ScenarioCapability::TargetDevice);
    }
    optional
}

/// Validated identity and qualification fields for one logical scenario.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScenarioMetadata {
    pub source_path: PathBuf,
    pub source_line: usize,
    pub feature: String,
    pub scenario: String,
    pub scenario_id: GherkinScenarioId,
    pub cases: Vec<ScenarioCaseMetadata>,
    pub requirement_id: RequirementId,
    pub criticality: RequirementCriticality,
    pub oracle_class: OracleClass,
    pub oracle_independence: OracleIndependence,
    pub automation: AutomationMode,
    pub clock: ClockControl,
    pub randomness: RandomnessControl,
    pub environment: AcceptanceEnvironment,
    pub platform_target: Option<PlatformTarget>,
    pub adapters: BTreeSet<ScenarioAdapter>,
    pub capabilities: BTreeSet<ScenarioCapability>,
}

impl ScenarioMetadata {
    #[must_use]
    pub fn execution_ids(&self) -> Vec<ScenarioExecutionId> {
        if self.cases.is_empty() {
            return vec![ScenarioExecutionId::ordinary(self.scenario_id.clone())];
        }
        self.cases
            .iter()
            .map(|case| {
                ScenarioExecutionId::outline(self.scenario_id.clone(), case.case_id().clone())
            })
            .collect()
    }
}

pub(crate) fn parse_canonical_seed(value: &str) -> Result<u64, String> {
    parse_canonical_u64(value, "seed")
}

fn parse_canonical_u64(value: &str, name: &str) -> Result<u64, String> {
    if value.is_empty() {
        return Err(format!("{name} must not be empty"));
    }
    if !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!("{name} must contain only ASCII decimal digits"));
    }
    let parsed = value
        .parse::<u64>()
        .map_err(|error| format!("{name} is outside the u64 range: {error}"))?;
    if parsed.to_string() != value {
        return Err(format!("{name} must use canonical decimal encoding"));
    }
    Ok(parsed)
}

const fn greatest_common_divisor(mut left: u64, mut right: u64) -> u64 {
    while right != 0 {
        let remainder = left % right;
        left = right;
        right = remainder;
    }
    left
}

pub(crate) fn parse_criticality(value: &str) -> Option<RequirementCriticality> {
    match value {
        "advisory" => Some(RequirementCriticality::Advisory),
        "required" => Some(RequirementCriticality::Required),
        "critical" => Some(RequirementCriticality::Critical),
        _ => None,
    }
}

pub(crate) const fn criticality_tag(value: RequirementCriticality) -> &'static str {
    match value {
        RequirementCriticality::Advisory => "advisory",
        RequirementCriticality::Required => "required",
        RequirementCriticality::Critical => "critical",
    }
}

pub(crate) fn parse_independence(value: &str) -> Option<OracleIndependence> {
    match value {
        "implementation-coupled" => Some(OracleIndependence::ImplementationCoupled),
        "independently-derived" => Some(OracleIndependence::IndependentlyDerived),
        "external-authority" => Some(OracleIndependence::ExternalAuthority),
        "independent-human-judgment" => Some(OracleIndependence::IndependentHumanJudgment),
        _ => None,
    }
}

pub(crate) const fn independence_tag(value: OracleIndependence) -> &'static str {
    match value {
        OracleIndependence::ImplementationCoupled => "implementation-coupled",
        OracleIndependence::IndependentlyDerived => "independently-derived",
        OracleIndependence::ExternalAuthority => "external-authority",
        OracleIndependence::IndependentHumanJudgment => "independent-human-judgment",
    }
}
