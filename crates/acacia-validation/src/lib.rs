mod assessment;
mod catalog;
mod evidence;
mod evidence_error;
mod evidence_validation;
mod id;
mod model;
mod seed;

pub use assessment::{AssessmentError, CatalogAssessment, RequirementAssessment};
pub use catalog::{CatalogIssue, CatalogValidationError, ValidationCatalog};
pub use evidence::{
    EvidenceArtifact, EvidenceBundle, EvidenceDigest, EvidenceMapping, NegativeControlEvidence,
    NegativeControlOutcome, RunIdentity, TargetCardinality,
};
pub use evidence_error::{EvidenceIssue, EvidenceValidationError, ObservationKind};
pub use id::{RequirementId, RequirementIdError};
pub use model::{
    CatalogCompleteness, NegativeControl, Oracle, OracleClass, OracleClassError,
    OracleIndependence, Requirement, RequirementCriticality, RequirementInventory, SourceAuthority,
    SourceProvenance, SourceUse, ValidationOutcome,
};
pub use seed::representative_catalog;

#[cfg(test)]
mod evidence_tests;
#[cfg(test)]
mod tests;
