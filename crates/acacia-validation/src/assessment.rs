use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use crate::{
    CatalogCompleteness, CatalogValidationError, EvidenceBundle, EvidenceDigest, EvidenceMapping,
    EvidenceValidationError, MutationOutcome, NegativeControlOutcome, Oracle, OracleClass,
    Requirement, RequirementCriticality, RequirementId, ValidationCatalog, ValidationOutcome,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequirementAssessment {
    pub requirement_id: RequirementId,
    pub outcome: ValidationOutcome,
    pub explanation: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogAssessment {
    pub run_id: EvidenceDigest,
    pub completeness: CatalogCompleteness,
    pub requirements: Vec<RequirementAssessment>,
}

impl CatalogAssessment {
    pub fn outcome(&self) -> ValidationOutcome {
        if self
            .requirements
            .iter()
            .any(|assessment| assessment.outcome == ValidationOutcome::Failed)
        {
            return ValidationOutcome::Failed;
        }
        if self
            .requirements
            .iter()
            .any(|assessment| assessment.outcome == ValidationOutcome::Disputed)
        {
            return ValidationOutcome::Disputed;
        }
        if !self.completeness.is_complete() {
            return ValidationOutcome::NotRun;
        }

        for outcome in [
            ValidationOutcome::Unavailable,
            ValidationOutcome::Unsupported,
            ValidationOutcome::ManualRequired,
            ValidationOutcome::Skipped,
            ValidationOutcome::NotRun,
        ] {
            if self
                .requirements
                .iter()
                .any(|assessment| assessment.outcome == outcome)
            {
                return outcome;
            }
        }

        if self.requirements.is_empty() {
            ValidationOutcome::NotRun
        } else {
            ValidationOutcome::Passed
        }
    }

    pub fn qualifies_scope(&self) -> bool {
        self.completeness.is_complete() && self.outcome() == ValidationOutcome::Passed
    }
}

#[derive(Debug)]
pub enum AssessmentError {
    Catalog(CatalogValidationError),
    Evidence(EvidenceValidationError),
    CatalogDigestMismatch {
        expected: EvidenceDigest,
        actual: EvidenceDigest,
    },
}

impl fmt::Display for AssessmentError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Catalog(error) => error.fmt(formatter),
            Self::Evidence(error) => error.fmt(formatter),
            Self::CatalogDigestMismatch { expected, actual } => write!(
                formatter,
                "evidence binds catalog `{actual}` but assessment requires `{expected}`"
            ),
        }
    }
}

impl std::error::Error for AssessmentError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Catalog(error) => Some(error),
            Self::Evidence(error) => Some(error),
            Self::CatalogDigestMismatch { .. } => None,
        }
    }
}

impl From<CatalogValidationError> for AssessmentError {
    fn from(error: CatalogValidationError) -> Self {
        Self::Catalog(error)
    }
}

impl From<EvidenceValidationError> for AssessmentError {
    fn from(error: EvidenceValidationError) -> Self {
        Self::Evidence(error)
    }
}

impl ValidationCatalog {
    pub fn assess(&self, evidence: &EvidenceBundle) -> Result<CatalogAssessment, AssessmentError> {
        self.validate()?;
        evidence.validate()?;
        let catalog_digest = self.digest()?;
        let evidence_catalog = evidence.run().provenance().catalog_digest();
        if evidence_catalog != &catalog_digest {
            return Err(AssessmentError::CatalogDigestMismatch {
                expected: catalog_digest,
                actual: evidence_catalog.clone(),
            });
        }
        let mut mappings = BTreeMap::<&RequirementId, Vec<&EvidenceMapping>>::new();
        for mapping in evidence.mappings() {
            mappings
                .entry(mapping.requirement_id())
                .or_default()
                .push(mapping);
        }

        let mut assessments = self
            .requirements
            .iter()
            .map(|requirement| {
                let evidence = mappings.remove(&requirement.id).unwrap_or_default();
                assess_requirement(requirement, &evidence)
            })
            .collect::<Vec<_>>();

        for (unknown_id, unknown_mappings) in mappings {
            assessments.push(RequirementAssessment {
                requirement_id: unknown_id.clone(),
                outcome: ValidationOutcome::Disputed,
                explanation: format!(
                    "{} evidence mapping(s) reference an unknown requirement",
                    unknown_mappings.len()
                ),
            });
        }

        Ok(CatalogAssessment {
            run_id: evidence.run().id().clone(),
            completeness: self.completeness.clone(),
            requirements: assessments,
        })
    }
}

fn assess_requirement(
    requirement: &Requirement,
    evidence: &[&EvidenceMapping],
) -> RequirementAssessment {
    if evidence.is_empty() {
        return assessment(
            requirement,
            ValidationOutcome::NotRun,
            "no evidence was mapped to the requirement",
        );
    }

    let oracle_by_id = requirement
        .oracles
        .iter()
        .map(|oracle| (&oracle.id, oracle))
        .collect::<BTreeMap<_, _>>();
    let definition_by_id = requirement
        .evidence
        .iter()
        .map(|definition| (&definition.id, definition))
        .collect::<BTreeMap<_, _>>();
    let mut observed_definitions = BTreeSet::new();
    for mapping in evidence {
        let Some(definition) = definition_by_id.get(mapping.definition_id()) else {
            return assessment(
                requirement,
                ValidationOutcome::Disputed,
                "evidence references a definition not declared by the requirement",
            );
        };
        if !observed_definitions.insert(mapping.definition_id()) {
            return assessment(
                requirement,
                ValidationOutcome::Disputed,
                "multiple mappings replay the same declared evidence definition",
            );
        }
        if &definition.oracle_id != mapping.oracle_id()
            || definition.environment != mapping.environment()
        {
            return assessment(
                requirement,
                ValidationOutcome::Disputed,
                "evidence does not match its declared oracle and environment boundary",
            );
        }
    }
    if evidence
        .iter()
        .any(|mapping| !oracle_by_id.contains_key(mapping.oracle_id()))
    {
        return assessment(
            requirement,
            ValidationOutcome::Disputed,
            "evidence references an oracle not declared by the requirement",
        );
    }

    for outcome in [
        ValidationOutcome::Failed,
        ValidationOutcome::Disputed,
        ValidationOutcome::Unavailable,
        ValidationOutcome::Unsupported,
        ValidationOutcome::ManualRequired,
        ValidationOutcome::Skipped,
        ValidationOutcome::NotRun,
    ] {
        if evidence.iter().any(|mapping| mapping.outcome() == outcome) {
            return assessment(
                requirement,
                outcome,
                "at least one declared evidence boundary reports this non-passing outcome",
            );
        }
    }
    if requirement
        .evidence
        .iter()
        .any(|definition| definition.required && !observed_definitions.contains(&definition.id))
    {
        return assessment(
            requirement,
            ValidationOutcome::NotRun,
            "one or more required evidence/environment boundaries have no mapping",
        );
    }
    if evidence
        .iter()
        .any(|mapping| mapping.outcome() != ValidationOutcome::Passed)
    {
        return assessment(
            requirement,
            ValidationOutcome::Disputed,
            "evidence uses an unknown execution outcome",
        );
    }

    let declared_controls = requirement
        .negative_controls
        .iter()
        .map(|control| (&control.id, control))
        .collect::<BTreeMap<_, _>>();
    let mut mapped_controls = BTreeMap::new();
    for mapping in evidence {
        for mapped in mapping.negative_controls() {
            if !declared_controls.contains_key(mapped.id()) {
                return assessment(
                    requirement,
                    ValidationOutcome::Disputed,
                    format!(
                        "negative-control evidence references undeclared control `{}`",
                        mapped.id()
                    ),
                );
            }
            mapped_controls
                .entry(mapped.id())
                .or_insert_with(Vec::new)
                .push((*mapping, mapped));
        }
    }

    let mut missing_control = None;
    let mut executed_controls = Vec::new();
    for control in &requirement.negative_controls {
        let mapped = mapped_controls
            .get(&control.id)
            .map(Vec::as_slice)
            .unwrap_or_default();
        if mapped.len() > 1 {
            return assessment(
                requirement,
                ValidationOutcome::Disputed,
                format!(
                    "negative control `{}` is evidenced more than once",
                    control.id
                ),
            );
        }
        let Some((mapping, mapped)) = mapped.first().copied() else {
            missing_control.get_or_insert(&control.id);
            continue;
        };
        if mapping.oracle_id() != &control.oracle_id {
            return assessment(
                requirement,
                ValidationOutcome::Disputed,
                format!(
                    "negative control `{}` is bound to oracle `{}` instead of `{}`",
                    control.id,
                    mapping.oracle_id(),
                    control.oracle_id
                ),
            );
        }
        if mapped.mutation_evidence().mutation_id() != &control.mutation_id {
            return assessment(
                requirement,
                ValidationOutcome::Disputed,
                format!(
                    "negative control `{}` records mutation `{}` instead of `{}`",
                    control.id,
                    mapped.mutation_evidence().mutation_id(),
                    control.mutation_id
                ),
            );
        }
        if requirement.criticality == RequirementCriticality::Critical
            && !oracle_by_id
                .get(&control.oracle_id)
                .is_some_and(|oracle| oracle_qualifies_critical(oracle))
        {
            return assessment(
                requirement,
                ValidationOutcome::Disputed,
                format!(
                    "negative control `{}` is not detected by its declared qualified oracle",
                    control.id
                ),
            );
        }
        executed_controls.push((control, mapped));
    }

    if let Some((control, _)) = executed_controls.iter().find(|(_, mapped)| {
        mapped.mutation_evidence().outcome() == MutationOutcome::Survived
            || mapped.outcome() == NegativeControlOutcome::Missed
    }) {
        return assessment(
            requirement,
            ValidationOutcome::Failed,
            format!("negative control `{}` was not detected", control.id),
        );
    }
    if let Some((control, _)) = executed_controls
        .iter()
        .find(|(_, mapped)| mapped.mutation_evidence().outcome() == MutationOutcome::Unviable)
    {
        return assessment(
            requirement,
            ValidationOutcome::Disputed,
            format!("negative control `{}` was not viable", control.id),
        );
    }
    if let Some((control, _)) = executed_controls
        .iter()
        .find(|(_, mapped)| mapped.mutation_evidence().outcome() == MutationOutcome::Timeout)
    {
        return assessment(
            requirement,
            ValidationOutcome::NotRun,
            format!("negative control `{}` timed out", control.id),
        );
    }
    if let Some(control_id) = missing_control {
        return assessment(
            requirement,
            ValidationOutcome::NotRun,
            format!("negative control `{control_id}` has no evidence"),
        );
    }
    if executed_controls
        .iter()
        .any(|(_, mapped)| mapped.outcome() != NegativeControlOutcome::Detected)
    {
        return assessment(
            requirement,
            ValidationOutcome::Disputed,
            "negative-control evidence uses an unknown outcome",
        );
    }

    assessment(
        requirement,
        ValidationOutcome::Passed,
        "digest-validated evidence satisfies the declared oracle policy",
    )
}

fn oracle_qualifies_critical(oracle: &Oracle) -> bool {
    oracle.independence.is_independent()
        && oracle.strength.qualifies_critical()
        && oracle.boundary.qualifies_critical()
        && !matches!(
            oracle.class,
            OracleClass::Property
                | OracleClass::RoundTrip
                | OracleClass::StructuralInspection
                | OracleClass::RegressionSnapshot
        )
}

fn assessment(
    requirement: &Requirement,
    outcome: ValidationOutcome,
    explanation: impl Into<String>,
) -> RequirementAssessment {
    RequirementAssessment {
        requirement_id: requirement.id.clone(),
        outcome,
        explanation: explanation.into(),
    }
}
