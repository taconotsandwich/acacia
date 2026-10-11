use std::collections::{BTreeMap, BTreeSet};

use acacia_validation::ValidationOutcome;

use crate::{
    AutomatedEvidenceEnvelope, AutomatedRunAuthority, AutomationMode, ExecutionTarget,
    FixtureIdentity, ManualEvidenceSubmission, PlatformTarget, ReviewedFeatureCorpus,
    ScenarioReviewStatus,
};

use super::{
    catalog_from_metadata, invalid_input, qualify_acceptance_report, qualify_manual_evidence,
    require_fixture_inventory, require_nonempty, AcceptanceQualification,
    AcceptanceQualificationError, TrustedRepository,
};

pub const COMPLETE_ACCEPTANCE_CATALOG_MARKER: &str = "ACACIA_ACCEPTANCE_CATALOG_COMPLETE";

// The complete catalog qualifies one host's run, so it counts the device platforms as skipped
// instead of requiring their evidence: no dev host runs the Windows scenarios yet, and the iOS
// and Android scenarios run as optional rows on a device the user boots.
const SKIPPED_CATALOG_TARGETS: [ExecutionTarget; 3] = [
    ExecutionTarget::for_platform(AutomationMode::Automated, PlatformTarget::Windows),
    ExecutionTarget::for_platform(AutomationMode::Automated, PlatformTarget::Ios),
    ExecutionTarget::for_platform(AutomationMode::Automated, PlatformTarget::Android),
];

#[derive(Debug)]
pub struct AcceptanceEvidenceSubmission {
    pub envelope: AutomatedEvidenceEnvelope,
    pub authority: AutomatedRunAuthority,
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

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct AcceptanceCatalogCounts {
    selected: u64,
    passed: u64,
    failed: u64,
    unavailable: u64,
    skipped: u64,
    disputed: u64,
    run_failures: u64,
}

impl AcceptanceCatalogCounts {
    #[must_use]
    pub const fn selected(self) -> u64 {
        self.selected
    }

    #[must_use]
    pub const fn passed(self) -> u64 {
        self.passed
    }

    #[must_use]
    pub const fn failed(self) -> u64 {
        self.failed
    }

    #[must_use]
    pub const fn unavailable(self) -> u64 {
        self.unavailable
    }

    #[must_use]
    pub const fn skipped(self) -> u64 {
        self.skipped
    }

    #[must_use]
    pub const fn disputed(self) -> u64 {
        self.disputed
    }

    #[must_use]
    pub const fn run_failures(self) -> u64 {
        self.run_failures
    }

    fn add(
        &mut self,
        projection: &crate::evidence::AutomatedQualificationProjection,
    ) -> Result<(), AcceptanceQualificationError> {
        let counts = projection.outcome_counts;
        for (total, value, field) in [
            (&mut self.selected, counts.selected, "selected"),
            (&mut self.passed, counts.passed, "passed"),
            (&mut self.failed, counts.failed, "failed"),
            (&mut self.unavailable, counts.unavailable, "unavailable"),
            (&mut self.skipped, counts.skipped, "skipped"),
            (&mut self.disputed, counts.disputed, "disputed"),
            (
                &mut self.run_failures,
                projection.run_failures.len() as u64,
                "run failures",
            ),
        ] {
            *total = total.checked_add(value).ok_or_else(|| {
                invalid_input(format!(
                    "complete acceptance catalog {field} count overflowed"
                ))
            })?;
        }
        Ok(())
    }

    fn terminal_count(self) -> Option<u64> {
        self.passed
            .checked_add(self.failed)?
            .checked_add(self.unavailable)?
            .checked_add(self.skipped)?
            .checked_add(self.disputed)
    }
}

#[derive(Debug)]
pub struct CompleteAcceptanceCatalogQualification {
    aggregate: AcceptanceAggregateQualification,
    counts: AcceptanceCatalogCounts,
}

impl CompleteAcceptanceCatalogQualification {
    #[must_use]
    pub const fn counts(&self) -> AcceptanceCatalogCounts {
        self.counts
    }

    #[must_use]
    pub fn executions(&self) -> &[AcceptanceExecutionQualification] {
        self.aggregate.executions()
    }

    #[must_use]
    pub fn outcome(&self) -> ValidationOutcome {
        self.aggregate.outcome()
    }

    #[must_use]
    pub fn qualifies_scope(&self) -> bool {
        self.aggregate.qualifies_scope()
    }

    #[must_use]
    pub fn marker(&self) -> String {
        format!(
            "{COMPLETE_ACCEPTANCE_CATALOG_MARKER} selected={} passed={} failed={} \
             unavailable={} skipped={} disputed={} run_failures={} targets={}",
            self.counts.selected,
            self.counts.passed,
            self.counts.failed,
            self.counts.unavailable,
            self.counts.skipped,
            self.counts.disputed,
            self.counts.run_failures,
            self.aggregate.executions.len(),
        )
    }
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

pub fn qualify_complete_acceptance_catalog(
    reviewed: &ReviewedFeatureCorpus,
    fixtures: &BTreeMap<String, FixtureIdentity>,
    submissions: Vec<AcceptanceEvidenceSubmission>,
    repository_revision: &str,
) -> Result<CompleteAcceptanceCatalogQualification, AcceptanceQualificationError> {
    qualify_complete_acceptance_catalog_skipping(
        reviewed,
        fixtures,
        submissions,
        repository_revision,
        &SKIPPED_CATALOG_TARGETS,
    )
}

pub(super) fn qualify_complete_acceptance_catalog_skipping(
    reviewed: &ReviewedFeatureCorpus,
    fixtures: &BTreeMap<String, FixtureIdentity>,
    submissions: Vec<AcceptanceEvidenceSubmission>,
    repository_revision: &str,
    skipped: &[ExecutionTarget],
) -> Result<CompleteAcceptanceCatalogQualification, AcceptanceQualificationError> {
    require_nonempty(repository_revision, "repository revision")?;
    let metadata = reviewed.metadata();
    if metadata.is_empty() {
        return Err(invalid_input(
            "complete acceptance catalog requires validated scenario metadata".to_owned(),
        ));
    }
    let all_execution_ids = metadata
        .iter()
        .flat_map(crate::ScenarioMetadata::execution_ids)
        .collect::<BTreeSet<_>>();
    let expected_execution_ids = metadata
        .iter()
        .filter(|scenario| !skipped.contains(&ExecutionTarget::from_metadata(scenario)))
        .flat_map(crate::ScenarioMetadata::execution_ids)
        .collect::<BTreeSet<_>>();
    let expected_execution_count = metadata
        .iter()
        .map(|scenario| scenario.execution_ids().len())
        .sum::<usize>();
    if all_execution_ids.len() != expected_execution_count {
        return Err(invalid_input(
            "reviewed feature corpus repeats an execution identity".to_owned(),
        ));
    }
    let all_targets = metadata
        .iter()
        .map(ExecutionTarget::from_metadata)
        .collect::<BTreeSet<_>>();
    if all_targets.iter().any(|target| !target.is_automated()) {
        return Err(invalid_input(
            "complete automated acceptance catalog contains a manual execution target".to_owned(),
        ));
    }
    let disputed_scenario_ids = reviewed
        .catalog()
        .entries()
        .iter()
        .filter(|entry| entry.review_status() == ScenarioReviewStatus::Disputed)
        .map(|entry| entry.scenario_id().to_string())
        .collect::<Vec<_>>();
    if !disputed_scenario_ids.is_empty() {
        return Err(invalid_input(format!(
            "complete acceptance catalog contains disputed scenarios {disputed_scenario_ids:?}"
        )));
    }
    let expected_targets = all_targets
        .iter()
        .copied()
        .filter(|target| !skipped.contains(target))
        .collect::<BTreeSet<_>>();
    if submissions.len() != expected_targets.len() {
        return Err(invalid_input(format!(
            "complete acceptance catalog requires {} execution targets; found {}",
            expected_targets.len(),
            submissions.len()
        )));
    }

    let first = submissions.first().ok_or_else(|| {
        invalid_input("complete acceptance catalog contains no evidence".to_owned())
    })?;
    let first_envelope = &first.envelope;
    let first_run = first_envelope.run();
    let first_provenance = first_envelope.provenance();
    let mut actual_targets = BTreeSet::new();
    let mut actual_execution_ids = BTreeSet::new();
    let mut counts = AcceptanceCatalogCounts::default();
    for submission in &submissions {
        let envelope = &submission.envelope;
        let target = envelope.target();
        if !actual_targets.insert(target) {
            return Err(invalid_input(format!(
                "complete acceptance catalog repeats execution target `{target}`"
            )));
        }
        if envelope.catalog_digest() != first_envelope.catalog_digest()
            || envelope.executable_digest() != first_envelope.executable_digest()
            || envelope.feature_corpus_digest() != first_envelope.feature_corpus_digest()
            || envelope.fixture_inventory_digest() != first_envelope.fixture_inventory_digest()
            || envelope.repository_revision() != first_envelope.repository_revision()
            || envelope.run().executor() != first_run.executor()
            || envelope.provenance().repository() != first_provenance.repository()
            || envelope.provenance().host_triple() != first_provenance.host_triple()
            || envelope.provenance().tool_versions() != first_provenance.tool_versions()
            || envelope.provenance().features() != first_provenance.features()
            || envelope.provenance().seed() != first_provenance.seed()
        {
            return Err(invalid_input(format!(
                "complete acceptance target `{target}` differs from the shared catalog run subject"
            )));
        }
        let projection = envelope.qualification_view().evidence;
        if projection.outcome_counts.selected != projection.scenarios.len() as u64 {
            return Err(invalid_input(format!(
                "complete acceptance target `{target}` selected {} cases but contains {} scenario records",
                projection.outcome_counts.selected,
                projection.scenarios.len()
            )));
        }
        let terminal_count = projection
            .outcome_counts
            .passed
            .checked_add(projection.outcome_counts.failed)
            .and_then(|count| count.checked_add(projection.outcome_counts.unavailable))
            .and_then(|count| count.checked_add(projection.outcome_counts.skipped))
            .and_then(|count| count.checked_add(projection.outcome_counts.disputed))
            .ok_or_else(|| invalid_input("acceptance target count overflowed".to_owned()))?;
        if terminal_count != projection.outcome_counts.selected {
            return Err(invalid_input(format!(
                "complete acceptance target `{target}` terminal counts do not equal its selected count"
            )));
        }
        if projection.outcome_counts.skipped != 0
            || projection.outcome_counts.disputed != 0
            || !projection.run_failures.is_empty()
        {
            return Err(invalid_input(format!(
                "complete acceptance target `{target}` contains skipped={}, disputed={}, or run_failures={}",
                projection.outcome_counts.skipped,
                projection.outcome_counts.disputed,
                projection.run_failures.len()
            )));
        }
        for scenario in &projection.scenarios {
            if !actual_execution_ids.insert(scenario.metadata.execution_id.clone()) {
                return Err(invalid_input(format!(
                    "complete acceptance catalog repeats execution identity `{}`",
                    scenario.metadata.execution_id
                )));
            }
        }
        counts.add(projection)?;
    }

    if actual_targets != expected_targets {
        return Err(invalid_input(format!(
            "complete acceptance target inventory differs: missing={:?}, unexpected={:?}",
            expected_targets
                .difference(&actual_targets)
                .collect::<Vec<_>>(),
            actual_targets
                .difference(&expected_targets)
                .collect::<Vec<_>>()
        )));
    }
    if actual_execution_ids != expected_execution_ids {
        return Err(invalid_input(format!(
            "complete acceptance execution inventory differs: missing={:?}, unexpected={:?}",
            expected_execution_ids
                .difference(&actual_execution_ids)
                .collect::<Vec<_>>(),
            actual_execution_ids
                .difference(&expected_execution_ids)
                .collect::<Vec<_>>()
        )));
    }
    if counts.selected != expected_execution_ids.len() as u64
        || counts.terminal_count() != Some(counts.selected)
    {
        return Err(invalid_input(format!(
            "complete acceptance counts do not account for all {} reviewed cases",
            expected_execution_ids.len()
        )));
    }
    let skipped_cases = (all_execution_ids.len() - expected_execution_ids.len()) as u64;
    counts.selected += skipped_cases;
    counts.skipped += skipped_cases;

    let mut aggregate = qualify_acceptance_reports(
        reviewed,
        fixtures,
        submissions,
        Vec::new(),
        repository_revision,
    )?;
    for execution in &mut aggregate.executions {
        if skipped.contains(&execution.target) {
            execution.outcome = ValidationOutcome::Skipped;
        }
    }
    if !aggregate.disputed_scenario_ids().is_empty()
        || aggregate.executions().iter().any(|execution| {
            execution.qualification.is_none() && !skipped.contains(&execution.target)
        })
    {
        return Err(invalid_input(
            "complete acceptance catalog did not qualify every reviewed execution target"
                .to_owned(),
        ));
    }
    Ok(CompleteAcceptanceCatalogQualification { aggregate, counts })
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
    require_fixture_inventory(reviewed, fixtures)?;

    let mut disputed_scenario_ids = scenario_catalog
        .entries()
        .iter()
        .filter(|entry| entry.review_status() == ScenarioReviewStatus::Disputed)
        .map(|entry| entry.scenario_id().to_string())
        .collect::<Vec<_>>();
    disputed_scenario_ids.sort();
    let expected = metadata
        .iter()
        .map(ExecutionTarget::from_metadata)
        .collect::<BTreeSet<_>>();
    let mut automated_by_target = BTreeMap::new();
    let mut manual_by_target = BTreeMap::new();
    let mut run_ids = BTreeSet::new();
    for submission in submissions {
        let target = submission.envelope.target();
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
        if !run_ids.insert(submission.authority.run().id().clone()) {
            return Err(AcceptanceQualificationError::InvalidInput(format!(
                "acceptance execution targets reuse run identity `{}`",
                submission.authority.run().id()
            )));
        }
        if automated_by_target.insert(target, submission).is_some() {
            return Err(AcceptanceQualificationError::InvalidInput(format!(
                "duplicate acceptance evidence for execution target `{target}`"
            )));
        }
    }
    for submission in &manual_submissions {
        let target = submission.target();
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
                outcome: qualification.outcome(),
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
            &submission.authority,
            repository_revision,
            &submission.evidence_locator,
        )?;
        executions.push(AcceptanceExecutionQualification {
            target,
            outcome: qualification.outcome(),
            qualification: Some(qualification),
        });
    }
    Ok(AcceptanceAggregateQualification {
        executions,
        disputed_scenario_ids,
    })
}
