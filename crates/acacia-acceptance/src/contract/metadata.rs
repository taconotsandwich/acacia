use std::path::PathBuf;

use acacia_validation::{OracleClass, OracleIndependence, RequirementCriticality, RequirementId};

/// Execution class controlling where and how a scenario may run.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExecutionClass {
    Deterministic,
    Gpu,
    Wallclock,
    Manual,
}

impl ExecutionClass {
    #[must_use]
    pub fn tag(self) -> &'static str {
        match self {
            Self::Deterministic => "deterministic",
            Self::Gpu => "gpu",
            Self::Wallclock => "wallclock",
            Self::Manual => "manual",
        }
    }

    pub(crate) fn parse_tag(value: &str) -> Option<Self> {
        match value {
            "deterministic" => Some(Self::Deterministic),
            "gpu" => Some(Self::Gpu),
            "wallclock" => Some(Self::Wallclock),
            "manual" => Some(Self::Manual),
            _ => None,
        }
    }
}

/// Primary execution environment required by a scenario.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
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
    pub fn as_str(self) -> &'static str {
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

/// Validated identity and qualification fields for one logical scenario.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScenarioMetadata {
    pub source_path: PathBuf,
    pub source_line: usize,
    pub feature: String,
    pub scenario: String,
    pub scenario_id: String,
    pub requirement_id: RequirementId,
    pub criticality: RequirementCriticality,
    pub oracle_class: OracleClass,
    pub oracle_independence: OracleIndependence,
    pub environment: AcceptanceEnvironment,
    pub execution_class: ExecutionClass,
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
