use std::{fmt, str::FromStr};

use crate::RequirementId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequirementCriticality {
    Advisory,
    Required,
    Critical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OracleClass {
    Property,
    ReferenceModel,
    RoundTrip,
    StructuralInspection,
    Scenario,
    StateTransition,
    Metamorphic,
    RegressionSnapshot,
    ExternalConformance,
    HumanReview,
}

impl OracleClass {
    pub const ALL: [Self; 10] = [
        Self::Property,
        Self::ReferenceModel,
        Self::RoundTrip,
        Self::StructuralInspection,
        Self::Scenario,
        Self::StateTransition,
        Self::Metamorphic,
        Self::RegressionSnapshot,
        Self::ExternalConformance,
        Self::HumanReview,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Property => "property",
            Self::ReferenceModel => "reference-model",
            Self::RoundTrip => "round-trip",
            Self::StructuralInspection => "structural-inspection",
            Self::Scenario => "scenario",
            Self::StateTransition => "state-transition",
            Self::Metamorphic => "metamorphic",
            Self::RegressionSnapshot => "regression-snapshot",
            Self::ExternalConformance => "external-conformance",
            Self::HumanReview => "human-review",
        }
    }
}

impl FromStr for OracleClass {
    type Err = OracleClassError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|class| class.as_str() == value)
            .ok_or_else(|| OracleClassError {
                value: value.to_owned(),
            })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OracleClassError {
    value: String,
}

impl fmt::Display for OracleClassError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "unknown oracle class `{}`", self.value)
    }
}

impl std::error::Error for OracleClassError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OracleIndependence {
    ImplementationCoupled,
    IndependentlyDerived,
    ExternalAuthority,
    IndependentHumanJudgment,
}

impl OracleIndependence {
    pub fn is_independent(self) -> bool {
        !matches!(self, Self::ImplementationCoupled)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceAuthority {
    RepositoryContract,
    ExternalStandard,
    UntrustedCandidate,
}

impl SourceAuthority {
    pub fn is_trusted(self) -> bool {
        matches!(self, Self::RepositoryContract | Self::ExternalStandard)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceUse {
    Normative,
    Contextual,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceProvenance {
    pub origin: String,
    pub revision: String,
    pub document: String,
    pub locator: String,
    pub authority: SourceAuthority,
    pub source_use: SourceUse,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Oracle {
    pub id: String,
    pub class: OracleClass,
    pub independence: OracleIndependence,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NegativeControl {
    pub id: String,
    pub mutation: String,
    pub expected_detection: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Requirement {
    pub id: RequirementId,
    pub statement: String,
    pub criticality: RequirementCriticality,
    pub sources: Vec<SourceProvenance>,
    pub oracles: Vec<Oracle>,
    pub negative_control: Option<NegativeControl>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogCompleteness {
    Complete {
        inventory: RequirementInventory,
    },
    Partial {
        rationale: String,
        omitted_scopes: Vec<String>,
    },
}

impl CatalogCompleteness {
    pub fn is_complete(&self) -> bool {
        matches!(self, Self::Complete { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequirementInventory {
    pub provenance: SourceProvenance,
    pub expected_requirement_ids: Vec<RequirementId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ValidationOutcome {
    Passed,
    Failed,
    NotRun,
    Skipped,
    Unavailable,
    ManualRequired,
    Unsupported,
    Disputed,
}

impl ValidationOutcome {
    pub const ALL: [Self; 8] = [
        Self::Passed,
        Self::Failed,
        Self::NotRun,
        Self::Skipped,
        Self::Unavailable,
        Self::ManualRequired,
        Self::Unsupported,
        Self::Disputed,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Failed => "failed",
            Self::NotRun => "not-run",
            Self::Skipped => "skipped",
            Self::Unavailable => "unavailable",
            Self::ManualRequired => "manual-required",
            Self::Unsupported => "unsupported",
            Self::Disputed => "disputed",
        }
    }
}
