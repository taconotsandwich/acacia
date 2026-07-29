use std::collections::{BTreeMap, BTreeSet};

use acacia_validation::ValidationOutcome;

use crate::{
    AutomatedEvidenceEnvelope, AutomationMode, ExecutionTarget, FixtureIdentity,
    ManualEvidenceSubmission, ReviewedFeatureCorpus, ScenarioReviewStatus,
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
    pub target: ExecutionTarget,
    pub outcome: ValidationOutcome,
    pub qualification: Option<AcceptanceQualification>,
}

#[derive(Debug)]
pub struct AcceptanceAggregateQualification {
    executions: Vec<AcceptanceExecutionQualification>,
    disputed_scenario_ids: Vec<String>,
}

impl AcceptanceAggregateQualification {
    #[must_use]
    pub fn executions(&self) -> &[AcceptanceExecutionQualification] {
        &self.executions
    }

    #[must_use]
    pub fn disputed_scenario_ids(&self) -> &[String] {
        &self.disputed_scenario_ids
    }

    #[must_use]
    pub fn outcome(&self) -> ValidationOutcome {
        if self.executions.is_empty() {
            return if self.disputed_scenario_ids.is_empty() {
                ValidationOutcome::NotRun
            } else {
                ValidationOutcome::Disputed
            };
        }
        if self
            .executions
            .iter()
            .any(|execution| execution.outcome == ValidationOutcome::Failed)
        {
            return ValidationOutcome::Failed;
        }
        if !self.disputed_scenario_ids.is_empty() {
            return ValidationOutcome::Disputed;
        }
        for outcome in [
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
    reviewed: &ReviewedFeatureCorpus,
    fixtures: &BTreeMap<String, FixtureIdentity>,
    submissions: Vec<AcceptanceEvidenceSubmission>,
    manual_submissions: Vec<ManualEvidenceSubmission>,
    repository_revision: &str,
) -> Result<AcceptanceAggregateQualification, AcceptanceQualificationError> {
    let metadata = reviewed.metadata();
    let scenario_catalog = reviewed.catalog();
    require_nonempty(repository_revision, "repository revision")?;
    if metadata.is_empty() {
        return Err(AcceptanceQualificationError::InvalidInput(
            "aggregate acceptance qualification requires validated scenario metadata".to_owned(),
        ));
    }

    let repository = TrustedRepository::open(reviewed)?;
    repository.require_complete_inventory(metadata, scenario_catalog)?;
    catalog_from_metadata(
        &repository,
        scenario_catalog,
        metadata,
        repository_revision,
        None,
    )?
    .validate()?;
    require_fixture_inventory(metadata, fixtures)?;

    let approved_ids = scenario_catalog
        .entries()
        .iter()
        .filter(|entry| entry.review_status() == ScenarioReviewStatus::Approved)
        .map(|entry| entry.scenario_id())
        .collect::<BTreeSet<_>>();
    let mut disputed_scenario_ids = scenario_catalog
        .entries()
        .iter()
        .filter(|entry| entry.review_status() == ScenarioReviewStatus::Disputed)
        .map(|entry| entry.scenario_id().to_string())
        .collect::<Vec<_>>();
    disputed_scenario_ids.sort();
    let expected = metadata
        .iter()
        .filter(|scenario| approved_ids.contains(&scenario.scenario_id))
        .map(ExecutionTarget::from_metadata)
        .collect::<BTreeSet<_>>();
    let mut automated_by_target = BTreeMap::new();
    let mut manual_by_target = BTreeMap::new();
    let mut run_ids = BTreeSet::new();
    for submission in submissions {
        let target = submission.envelope.report().target();
        if !target.is_automated() {
            return Err(AcceptanceQualificationError::InvalidInput(
                "generic acceptance submissions cannot contain manual evidence".to_owned(),
            ));
        }
        if !expected.contains(&target) {
            return Err(AcceptanceQualificationError::InvalidInput(format!(
                "acceptance evidence declares unauthored execution target `{target}`"
            )));
        }
        require_nonempty(&submission.evidence_locator, "evidence locator")?;
        if !run_ids.insert(submission.envelope.run().id().clone()) {
            return Err(AcceptanceQualificationError::InvalidInput(format!(
                "acceptance execution targets reuse run identity `{}`",
                submission.envelope.run().id()
            )));
        }
        if automated_by_target.insert(target, submission).is_some() {
            return Err(AcceptanceQualificationError::InvalidInput(format!(
                "duplicate acceptance evidence for execution target `{target}`"
            )));
        }
    }
    for submission in &manual_submissions {
        let target = submission.report().target();
        if target.automation() != AutomationMode::Manual || !expected.contains(&target) {
            return Err(AcceptanceQualificationError::InvalidInput(
                "manual evidence was submitted for an unauthored execution target".to_owned(),
            ));
        }
        if !run_ids.insert(submission.run().id().clone()) {
            return Err(AcceptanceQualificationError::InvalidInput(format!(
                "acceptance execution targets reuse run identity `{}`",
                submission.run().id()
            )));
        }
        if manual_by_target.insert(target, submission).is_some() {
            return Err(AcceptanceQualificationError::InvalidInput(format!(
                "duplicate manual reviewer attestations for execution target `{target}`"
            )));
        }
    }

    let mut executions = Vec::with_capacity(expected.len());
    for target in expected {
        if target.automation() == AutomationMode::Manual {
            let Some(submission) = manual_by_target.remove(&target) else {
                executions.push(AcceptanceExecutionQualification {
                    target,
                    outcome: ValidationOutcome::ManualRequired,
                    qualification: None,
                });
                continue;
            };
            let qualification =
                qualify_manual_evidence(reviewed, fixtures, submission, repository_revision)?;
            executions.push(AcceptanceExecutionQualification {
                target,
                outcome: qualification.assessment.outcome(),
                qualification: Some(qualification),
            });
            continue;
        }
        let Some(submission) = automated_by_target.remove(&target) else {
            executions.push(AcceptanceExecutionQualification {
                target,
                outcome: ValidationOutcome::NotRun,
                qualification: None,
            });
            continue;
        };
        let qualification = qualify_acceptance_report(
            reviewed,
            fixtures,
            &submission.envelope,
            repository_revision,
            &submission.evidence_locator,
        )?;
        executions.push(AcceptanceExecutionQualification {
            target,
            outcome: qualification.assessment.outcome(),
            qualification: Some(qualification),
        });
    }
    Ok(AcceptanceAggregateQualification {
        executions,
        disputed_scenario_ids,
    })
}
