use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{EvidenceDefinitionId, EvidenceDigest, RequirementId};

mod diagnose;
mod inventory;
pub use diagnose::CompletenessRatchet;
pub use inventory::CompletenessInventoryParseError;

#[derive(Clone, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum WorkspaceSubject {
    Crate {
        package: String,
    },
    Target {
        package: String,
        target: String,
        target_kind: String,
        target_class: String,
    },
}

impl WorkspaceSubject {
    pub fn crate_package(package: impl Into<String>) -> Result<Self, CompletenessInputError> {
        Ok(Self::Crate {
            package: validated_label("package", package.into())?,
        })
    }

    pub fn target(
        package: impl Into<String>,
        target: impl Into<String>,
        target_kind: impl Into<String>,
        target_class: impl Into<String>,
    ) -> Result<Self, CompletenessInputError> {
        Ok(Self::Target {
            package: validated_label("package", package.into())?,
            target: validated_label("target", target.into())?,
            target_kind: validated_label("target kind", target_kind.into())?,
            target_class: validated_label("target class", target_class.into())?,
        })
    }

    #[must_use]
    pub fn package(&self) -> &str {
        match self {
            Self::Crate { package } | Self::Target { package, .. } => package,
        }
    }

    #[must_use]
    pub fn target_name(&self) -> Option<&str> {
        match self {
            Self::Crate { .. } => None,
            Self::Target { target, .. } => Some(target),
        }
    }

    #[must_use]
    pub fn target_kind(&self) -> Option<&str> {
        match self {
            Self::Crate { .. } => None,
            Self::Target { target_kind, .. } => Some(target_kind),
        }
    }

    #[must_use]
    pub fn target_class(&self) -> Option<&str> {
        match self {
            Self::Crate { .. } => None,
            Self::Target { target_class, .. } => Some(target_class),
        }
    }
}

impl fmt::Display for WorkspaceSubject {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Crate { package } => write!(formatter, "crate `{package}`"),
            Self::Target {
                package,
                target,
                target_kind,
                target_class,
            } => {
                write!(
                    formatter,
                    "target `{package}/{target}` ({target_kind}; {target_class})"
                )
            }
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConfigurationIdentity {
    package: String,
    target: String,
    configuration: String,
}

impl ConfigurationIdentity {
    pub fn new(
        package: impl Into<String>,
        target: impl Into<String>,
        configuration: impl Into<String>,
    ) -> Result<Self, CompletenessInputError> {
        Ok(Self {
            package: validated_label("package", package.into())?,
            target: validated_label("target", target.into())?,
            configuration: validated_label("configuration", configuration.into())?,
        })
    }

    #[must_use]
    pub fn package(&self) -> &str {
        &self.package
    }

    #[must_use]
    pub fn target(&self) -> &str {
        &self.target
    }

    #[must_use]
    pub fn configuration(&self) -> &str {
        &self.configuration
    }
}

impl fmt::Display for ConfigurationIdentity {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "configuration `{}/{}` ({})",
            self.package, self.target, self.configuration
        )
    }
}

#[derive(Clone, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "kebab-case",
    deny_unknown_fields
)]
pub enum CompletenessSubject {
    Workspace(WorkspaceSubject),
    Configuration(ConfigurationIdentity),
}

impl From<WorkspaceSubject> for CompletenessSubject {
    fn from(subject: WorkspaceSubject) -> Self {
        Self::Workspace(subject)
    }
}

impl From<ConfigurationIdentity> for CompletenessSubject {
    fn from(configuration: ConfigurationIdentity) -> Self {
        Self::Configuration(configuration)
    }
}

impl fmt::Display for CompletenessSubject {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Workspace(subject) => subject.fmt(formatter),
            Self::Configuration(configuration) => configuration.fmt(formatter),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CoverageMapping {
    subject: WorkspaceSubject,
    evidence_ids: Vec<EvidenceDefinitionId>,
}

impl CoverageMapping {
    #[must_use]
    pub fn new(subject: WorkspaceSubject, mut evidence_ids: Vec<EvidenceDefinitionId>) -> Self {
        evidence_ids.sort();
        evidence_ids.dedup();
        Self {
            subject,
            evidence_ids,
        }
    }

    #[must_use]
    pub fn subject(&self) -> &WorkspaceSubject {
        &self.subject
    }

    #[must_use]
    pub fn evidence_ids(&self) -> &[EvidenceDefinitionId] {
        &self.evidence_ids
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConfigurationReachability {
    identity: ConfigurationIdentity,
    reachable: bool,
}

impl ConfigurationReachability {
    #[must_use]
    pub fn new(identity: ConfigurationIdentity, reachable: bool) -> Self {
        Self {
            identity,
            reachable,
        }
    }

    #[must_use]
    pub fn identity(&self) -> &ConfigurationIdentity {
        &self.identity
    }

    #[must_use]
    pub const fn is_reachable(&self) -> bool {
        self.reachable
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EvidenceRegistration {
    id: EvidenceDefinitionId,
    requirement_id: Option<RequirementId>,
}

impl EvidenceRegistration {
    #[must_use]
    pub fn new(id: EvidenceDefinitionId, requirement_id: Option<RequirementId>) -> Self {
        Self { id, requirement_id }
    }

    #[must_use]
    pub fn id(&self) -> &EvidenceDefinitionId {
        &self.id
    }

    #[must_use]
    pub fn requirement_id(&self) -> Option<&RequirementId> {
        self.requirement_id.as_ref()
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CompletenessExclusion {
    subject: CompletenessSubject,
    rationale: String,
}

impl CompletenessExclusion {
    #[must_use]
    pub fn new(subject: impl Into<CompletenessSubject>, rationale: impl Into<String>) -> Self {
        Self {
            subject: subject.into(),
            rationale: rationale.into(),
        }
    }

    #[must_use]
    pub fn subject(&self) -> &CompletenessSubject {
        &self.subject
    }

    #[must_use]
    pub fn rationale(&self) -> &str {
        &self.rationale
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CompletenessInventory {
    catalog_digest: EvidenceDigest,
    workspace_subjects: Vec<WorkspaceSubject>,
    coverage: Vec<CoverageMapping>,
    configurations: Vec<ConfigurationReachability>,
    evidence: Vec<EvidenceRegistration>,
    exclusions: Vec<CompletenessExclusion>,
}

impl CompletenessInventory {
    #[must_use]
    pub fn new(
        catalog_digest: EvidenceDigest,
        workspace_subjects: Vec<WorkspaceSubject>,
        coverage: Vec<CoverageMapping>,
        configurations: Vec<ConfigurationReachability>,
        evidence: Vec<EvidenceRegistration>,
        exclusions: Vec<CompletenessExclusion>,
    ) -> Self {
        Self {
            catalog_digest,
            workspace_subjects,
            coverage,
            configurations,
            evidence,
            exclusions,
        }
    }

    #[must_use]
    pub fn catalog_digest(&self) -> &EvidenceDigest {
        &self.catalog_digest
    }

    #[must_use]
    pub fn workspace_subjects(&self) -> &[WorkspaceSubject] {
        &self.workspace_subjects
    }

    #[must_use]
    pub fn coverage(&self) -> &[CoverageMapping] {
        &self.coverage
    }

    #[must_use]
    pub fn configurations(&self) -> &[ConfigurationReachability] {
        &self.configurations
    }

    #[must_use]
    pub fn evidence(&self) -> &[EvidenceRegistration] {
        &self.evidence
    }

    #[must_use]
    pub fn exclusions(&self) -> &[CompletenessExclusion] {
        &self.exclusions
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CompletenessFindingKind {
    InvalidCatalog,
    CatalogDigestMismatch,
    CatalogDeclaresPartialCoverage,
    UnmappedWorkspaceSubject,
    UnreachableConfiguration,
    EvidenceWithoutRequirement,
    CatalogEvidenceUnregistered,
    AcceptedRequirementWithoutBoundary,
    CriticalClaimWithoutIndependentOracle,
    SnapshotOnlySemanticClaim,
    ExclusionWithoutRationale,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum CompletenessFinding {
    InvalidCatalog,
    CatalogDigestMismatch {
        inventory_catalog_digest: EvidenceDigest,
        actual_catalog_digest: EvidenceDigest,
    },
    CatalogDeclaresPartialCoverage,
    UnmappedWorkspaceSubject {
        subject: WorkspaceSubject,
    },
    UnreachableConfiguration {
        configuration: ConfigurationIdentity,
    },
    EvidenceWithoutRequirement {
        evidence_id: EvidenceDefinitionId,
        declared_requirement: Option<RequirementId>,
    },
    CatalogEvidenceUnregistered {
        evidence_id: EvidenceDefinitionId,
        requirement_id: RequirementId,
    },
    AcceptedRequirementWithoutBoundary {
        requirement_id: RequirementId,
    },
    CriticalClaimWithoutIndependentOracle {
        requirement_id: RequirementId,
    },
    SnapshotOnlySemanticClaim {
        requirement_id: RequirementId,
    },
    ExclusionWithoutRationale {
        subject: CompletenessSubject,
    },
}

impl CompletenessFinding {
    #[must_use]
    pub const fn kind(&self) -> CompletenessFindingKind {
        match self {
            Self::InvalidCatalog => CompletenessFindingKind::InvalidCatalog,
            Self::CatalogDigestMismatch { .. } => CompletenessFindingKind::CatalogDigestMismatch,
            Self::CatalogDeclaresPartialCoverage => {
                CompletenessFindingKind::CatalogDeclaresPartialCoverage
            }
            Self::UnmappedWorkspaceSubject { .. } => {
                CompletenessFindingKind::UnmappedWorkspaceSubject
            }
            Self::UnreachableConfiguration { .. } => {
                CompletenessFindingKind::UnreachableConfiguration
            }
            Self::EvidenceWithoutRequirement { .. } => {
                CompletenessFindingKind::EvidenceWithoutRequirement
            }
            Self::CatalogEvidenceUnregistered { .. } => {
                CompletenessFindingKind::CatalogEvidenceUnregistered
            }
            Self::AcceptedRequirementWithoutBoundary { .. } => {
                CompletenessFindingKind::AcceptedRequirementWithoutBoundary
            }
            Self::CriticalClaimWithoutIndependentOracle { .. } => {
                CompletenessFindingKind::CriticalClaimWithoutIndependentOracle
            }
            Self::SnapshotOnlySemanticClaim { .. } => {
                CompletenessFindingKind::SnapshotOnlySemanticClaim
            }
            Self::ExclusionWithoutRationale { .. } => {
                CompletenessFindingKind::ExclusionWithoutRationale
            }
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CompletenessReport {
    findings: Vec<CompletenessFinding>,
}

impl CompletenessReport {
    #[must_use]
    pub fn findings(&self) -> &[CompletenessFinding] {
        &self.findings
    }

    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.findings.is_empty()
    }

    #[must_use]
    pub fn count(&self, kind: CompletenessFindingKind) -> usize {
        self.findings
            .iter()
            .filter(|finding| finding.kind() == kind)
            .count()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompletenessInputError {
    field: &'static str,
    value: String,
}

impl CompletenessInputError {
    #[must_use]
    pub const fn field(&self) -> &'static str {
        self.field
    }

    #[must_use]
    pub fn value(&self) -> &str {
        &self.value
    }
}

impl fmt::Display for CompletenessInputError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "completeness inventory {} `{}` is empty or noncanonical",
            self.field, self.value
        )
    }
}

impl std::error::Error for CompletenessInputError {}

fn validated_label(field: &'static str, value: String) -> Result<String, CompletenessInputError> {
    let canonical = !value.trim().is_empty()
        && value == value.trim()
        && !value
            .chars()
            .any(|character| character.is_control() || character.is_whitespace());
    if canonical {
        Ok(value)
    } else {
        Err(CompletenessInputError { field, value })
    }
}

#[cfg(test)]
#[path = "tests/completeness/mod.rs"]
mod tests;
