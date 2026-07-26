use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use acacia_validation::ValidationOutcome;

use crate::{
    AutomatedEvidenceEnvelope, ExecutionClass, FixtureIdentity, ManualEvidenceSubmission,
    ScenarioMetadata,
};

use super::{
    catalog_from_metadata, qualify_acceptance_report, qualify_manual_evidence,
    require_fixture_inventory, require_nonempty, AcceptanceQualification,
    AcceptanceQualificationError, TrustedRepository,
};

#[derive(Debug)]
pub struct AcceptanceEvidenceSubmission {
    pub envelope: AutomatedEvidenceEnvelope,
    pub evidence_locator: String,
}

#[derive(Debug)]
pub struct AcceptanceExecutionQualification {
    pub execution_class: ExecutionClass,
    pub outcome: ValidationOutcome,
    pub qualification: Option<AcceptanceQualification>,
}

#[derive(Debug)]
pub struct AcceptanceAggregateQualification {
    executions: Vec<AcceptanceExecutionQualification>,
}

impl AcceptanceAggregateQualification {
    #[must_use]
    pub fn executions(&self) -> &[AcceptanceExecutionQualification] {
        &self.executions
    }

    #[must_use]
    pub fn outcome(&self) -> ValidationOutcome {
        if self.executions.is_empty() {
            return ValidationOutcome::NotRun;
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
            if self
                .executions
                .iter()
                .any(|execution| execution.outcome == outcome)
            {
                return outcome;
            }
        }
        ValidationOutcome::Passed
    }

    #[must_use]
    pub fn qualifies_scope(&self) -> bool {
        self.outcome() == ValidationOutcome::Passed
    }
}

pub fn qualify_acceptance_reports(
    repository_root: &Path,
    metadata: &[ScenarioMetadata],
    fixtures: &BTreeMap<String, FixtureIdentity>,
    submissions: Vec<AcceptanceEvidenceSubmission>,
    manual_submissions: Vec<ManualEvidenceSubmission>,
    repository_revision: &str,
) -> Result<AcceptanceAggregateQualification, AcceptanceQualificationError> {
    require_nonempty(repository_revision, "repository revision")?;
    if metadata.is_empty() {
        return Err(AcceptanceQualificationError::InvalidInput(
            "aggregate acceptance qualification requires validated scenario metadata".to_owned(),
        ));
    }

    let repository = TrustedRepository::open(repository_root)?;
    repository.require_complete_inventory(metadata)?;
    catalog_from_metadata(&repository, metadata, repository_revision, None)?.validate()?;
    require_fixture_inventory(metadata, fixtures)?;

    let expected = metadata
        .iter()
        .map(|scenario| scenario.execution_class)
        .collect::<BTreeSet<_>>();
    let mut by_class = BTreeMap::new();
    let mut run_ids = BTreeSet::new();
    for submission in submissions {
        let execution_class = submission.envelope.report().execution_class();
        if !execution_class.is_automated() {
            return Err(AcceptanceQualificationError::InvalidInput(
                "generic acceptance submissions cannot contain manual evidence".to_owned(),
            ));
        }
        if !expected.contains(&execution_class) {
            return Err(AcceptanceQualificationError::InvalidInput(format!(
                "acceptance evidence declares unauthored execution class `{execution_class}`"
            )));
        }
        require_nonempty(&submission.evidence_locator, "evidence locator")?;
        if !run_ids.insert(submission.envelope.run().id().clone()) {
            return Err(AcceptanceQualificationError::InvalidInput(format!(
                "acceptance execution classes reuse run identity `{}`",
                submission.envelope.run().id()
            )));
        }
        if by_class.insert(execution_class, submission).is_some() {
            return Err(AcceptanceQualificationError::InvalidInput(format!(
                "duplicate acceptance evidence for execution class `{execution_class}`"
            )));
        }
    }
    let manual_submission = match manual_submissions.as_slice() {
        [] => None,
        [submission] => {
            if !expected.contains(&ExecutionClass::Manual) {
                return Err(AcceptanceQualificationError::InvalidInput(
                    "manual evidence was submitted for an unauthored execution class".to_owned(),
                ));
            }
            if !run_ids.insert(submission.run().id().clone()) {
                return Err(AcceptanceQualificationError::InvalidInput(format!(
                    "acceptance execution classes reuse run identity `{}`",
                    submission.run().id()
                )));
            }
            Some(submission)
        }
        _ => {
            return Err(AcceptanceQualificationError::InvalidInput(
                "duplicate manual reviewer attestations for the manual execution class".to_owned(),
            ));
        }
    };

    let mut executions = Vec::with_capacity(expected.len());
    for execution_class in expected {
        if execution_class == ExecutionClass::Manual {
            let Some(submission) = manual_submission else {
                executions.push(AcceptanceExecutionQualification {
                    execution_class,
                    outcome: ValidationOutcome::ManualRequired,
                    qualification: None,
                });
                continue;
            };
            let qualification = qualify_manual_evidence(
                repository_root,
                metadata,
                fixtures,
                submission,
                repository_revision,
            )?;
            executions.push(AcceptanceExecutionQualification {
                execution_class,
                outcome: qualification.assessment.outcome(),
                qualification: Some(qualification),
            });
            continue;
        }
        let Some(submission) = by_class.remove(&execution_class) else {
            executions.push(AcceptanceExecutionQualification {
                execution_class,
                outcome: ValidationOutcome::NotRun,
                qualification: None,
            });
            continue;
        };
        let qualification = qualify_acceptance_report(
            repository_root,
            metadata,
            fixtures,
            &submission.envelope,
            repository_revision,
            &submission.evidence_locator,
        )?;
        executions.push(AcceptanceExecutionQualification {
            execution_class,
            outcome: qualification.assessment.outcome(),
            qualification: Some(qualification),
        });
    }
    Ok(AcceptanceAggregateQualification { executions })
}
