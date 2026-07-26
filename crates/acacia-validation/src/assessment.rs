use std::collections::{BTreeMap, BTreeSet};

use crate::{
    CatalogCompleteness, CatalogValidationError, Requirement, RequirementCriticality,
    RequirementId, ValidationCatalog, ValidationOutcome,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NegativeControlOutcome {
    Detected,
    Missed,
    NotRun,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NegativeControlEvidence {
    pub id: String,
    pub outcome: NegativeControlOutcome,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvidenceMapping {
    pub requirement_id: RequirementId,
    pub oracle_id: String,
    pub outcome: ValidationOutcome,
    pub negative_control: Option<NegativeControlEvidence>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequirementAssessment {
    pub requirement_id: RequirementId,
    pub outcome: ValidationOutcome,
    pub explanation: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogAssessment {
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

impl ValidationCatalog {
    pub fn assess(
        &self,
        evidence: &[EvidenceMapping],
    ) -> Result<CatalogAssessment, CatalogValidationError> {
        self.validate()?;
        let mut mappings = BTreeMap::<&RequirementId, Vec<&EvidenceMapping>>::new();
        for mapping in evidence {
            mappings
                .entry(&mapping.requirement_id)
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
        .map(|oracle| (oracle.id.as_str(), oracle))
        .collect::<BTreeMap<_, _>>();
    if evidence
        .iter()
        .any(|mapping| !oracle_by_id.contains_key(mapping.oracle_id.as_str()))
    {
        return assessment(
            requirement,
            ValidationOutcome::Disputed,
            "evidence references an oracle not declared by the requirement",
        );
    }

    let outcomes = evidence
        .iter()
        .map(|mapping| mapping.outcome)
        .collect::<BTreeSet<_>>();
    if outcomes.len() != 1 {
        return assessment(
            requirement,
            ValidationOutcome::Disputed,
            "mapped evidence reports contradictory outcomes",
        );
    }
    let outcome = *outcomes
        .first()
        .expect("non-empty evidence produces one or more outcomes");
    if outcome != ValidationOutcome::Passed {
        return assessment(
            requirement,
            outcome,
            "all mapped evidence reports the same non-passing outcome",
        );
    }

    if requirement.criticality == RequirementCriticality::Critical
        && !evidence.iter().any(|mapping| {
            oracle_by_id
                .get(mapping.oracle_id.as_str())
                .is_some_and(|oracle| oracle.independence.is_independent())
        })
    {
        return assessment(
            requirement,
            ValidationOutcome::Disputed,
            "passing evidence does not include a declared independent oracle",
        );
    }

    if let Some(control) = &requirement.negative_control {
        let control_evidence = evidence
            .iter()
            .filter_map(|mapping| mapping.negative_control.as_ref())
            .collect::<Vec<_>>();
        if control_evidence
            .iter()
            .any(|mapped| mapped.id != control.id)
        {
            return assessment(
                requirement,
                ValidationOutcome::Disputed,
                "negative-control evidence references an undeclared control",
            );
        }
        if control_evidence
            .iter()
            .any(|mapped| mapped.outcome == NegativeControlOutcome::Missed)
        {
            return assessment(
                requirement,
                ValidationOutcome::Failed,
                "the declared negative control was not detected",
            );
        }
        if !control_evidence
            .iter()
            .any(|mapped| mapped.outcome == NegativeControlOutcome::Detected)
        {
            return assessment(
                requirement,
                ValidationOutcome::Disputed,
                "passing evidence does not demonstrate the declared negative control",
            );
        }
    }

    assessment(
        requirement,
        ValidationOutcome::Passed,
        "mapped evidence satisfies the declared oracle policy",
    )
}

fn assessment(
    requirement: &Requirement,
    outcome: ValidationOutcome,
    explanation: &str,
) -> RequirementAssessment {
    RequirementAssessment {
        requirement_id: requirement.id.clone(),
        outcome,
        explanation: explanation.to_owned(),
    }
}
