use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use acacia_validation::{EvidenceDefinitionId, EvidenceDigest, NegativeControlId, OracleId};

use crate::{
    ExecutionTarget, FixtureIdentity, ObservationId, ScenarioExecutionId, ScenarioMetadata,
    ScenarioReviewStatus, contract::ScenarioEvidenceAuthority,
};

use super::{
    HarnessContractCode, ScenarioOutcome, ScenarioOutcomeEvidence, outcome::ScenarioOutcomeRecord,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct AutomatedRunFailure {
    code: HarnessContractCode,
    diagnostic: String,
}

impl AutomatedRunFailure {
    pub(crate) fn new(
        code: impl Into<String>,
        diagnostic: impl Into<String>,
    ) -> Result<Self, String> {
        let code = HarnessContractCode::parse(code.into()).map_err(|error| error.to_string())?;
        let diagnostic = diagnostic.into();
        if diagnostic.trim().is_empty() || diagnostic.trim() != diagnostic {
            return Err(
                "automated run failure diagnostic must be nonempty trimmed text".to_owned(),
            );
        }
        Ok(Self { code, diagnostic })
    }

    #[must_use]
    pub(crate) const fn code(&self) -> &HarnessContractCode {
        &self.code
    }

    #[must_use]
    pub(crate) fn diagnostic(&self) -> &str {
        &self.diagnostic
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ScenarioAuthorityRecord {
    execution_id: ScenarioExecutionId,
    metadata: ScenarioMetadata,
    evidence_id: EvidenceDefinitionId,
    oracle_id: OracleId,
    oracle_observation_ids: Vec<ObservationId>,
    negative_control_ids: Vec<NegativeControlId>,
    policy_digest: EvidenceDigest,
    review_status: ScenarioReviewStatus,
    reviewed_source_path: PathBuf,
    reviewed_source_digest: EvidenceDigest,
    feature_corpus_digest: EvidenceDigest,
    authority_digest: EvidenceDigest,
}

impl ScenarioAuthorityRecord {
    pub(crate) fn from_authority(authority: &ScenarioEvidenceAuthority) -> Self {
        let reviewed_source_path = authority.reviewed_source_path().to_owned();
        let mut metadata = authority.metadata().clone();
        metadata.source_path.clone_from(&reviewed_source_path);
        let oracle_observation_ids = authority
            .policy()
            .oracle_observation_ids()
            .iter()
            .cloned()
            .collect();
        let mut negative_control_ids = authority
            .policy()
            .negative_control_bindings()
            .iter()
            .map(|binding| binding.negative_control().id.clone())
            .collect::<Vec<_>>();
        negative_control_ids.sort();
        Self {
            execution_id: authority.execution_id().clone(),
            metadata,
            evidence_id: authority.policy().evidence_id().clone(),
            oracle_id: authority.policy().oracle_id().clone(),
            oracle_observation_ids,
            negative_control_ids,
            policy_digest: authority.policy().digest(),
            review_status: authority.review_status(),
            reviewed_source_path,
            reviewed_source_digest: authority.reviewed_source_digest().clone(),
            feature_corpus_digest: authority.feature_corpus_digest().clone(),
            authority_digest: authority.digest().clone(),
        }
    }

    #[must_use]
    pub(crate) const fn execution_id(&self) -> &ScenarioExecutionId {
        &self.execution_id
    }

    #[must_use]
    pub(crate) const fn metadata(&self) -> &ScenarioMetadata {
        &self.metadata
    }

    #[must_use]
    pub(crate) const fn evidence_id(&self) -> &EvidenceDefinitionId {
        &self.evidence_id
    }

    #[must_use]
    pub(crate) const fn oracle_id(&self) -> &OracleId {
        &self.oracle_id
    }

    #[must_use]
    pub(crate) fn oracle_observation_ids(&self) -> &[ObservationId] {
        &self.oracle_observation_ids
    }

    #[must_use]
    pub(crate) fn negative_control_ids(&self) -> &[NegativeControlId] {
        &self.negative_control_ids
    }

    #[must_use]
    pub(crate) const fn policy_digest(&self) -> &EvidenceDigest {
        &self.policy_digest
    }

    #[must_use]
    pub(crate) const fn review_status(&self) -> ScenarioReviewStatus {
        self.review_status
    }

    #[must_use]
    pub(crate) fn reviewed_source_path(&self) -> &Path {
        &self.reviewed_source_path
    }

    #[must_use]
    pub(crate) const fn reviewed_source_digest(&self) -> &EvidenceDigest {
        &self.reviewed_source_digest
    }

    #[must_use]
    pub(crate) const fn feature_corpus_digest(&self) -> &EvidenceDigest {
        &self.feature_corpus_digest
    }

    #[must_use]
    pub(crate) const fn authority_digest(&self) -> &EvidenceDigest {
        &self.authority_digest
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct AutomatedScenarioEvidenceRecord {
    authority: ScenarioAuthorityRecord,
    fixture: Option<FixtureIdentity>,
    outcome: ScenarioOutcomeRecord,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct AutomatedEvidenceSummary {
    selected: usize,
    passed: usize,
    failed: usize,
    unavailable: usize,
    skipped: usize,
    disputed: usize,
}

impl AutomatedEvidenceSummary {
    fn from_records(records: &[AutomatedScenarioEvidenceRecord]) -> Self {
        let mut summary = Self {
            selected: records.len(),
            ..Self::default()
        };
        for record in records {
            match record.outcome() {
                ScenarioOutcome::Passed => summary.passed += 1,
                ScenarioOutcome::Failed => summary.failed += 1,
                ScenarioOutcome::Unavailable => summary.unavailable += 1,
                ScenarioOutcome::Skipped => summary.skipped += 1,
                ScenarioOutcome::Disputed => summary.disputed += 1,
            }
        }
        summary
    }

    #[must_use]
    pub(crate) const fn selected(self) -> usize {
        self.selected
    }

    #[must_use]
    pub(crate) const fn passed(self) -> usize {
        self.passed
    }

    #[must_use]
    pub(crate) const fn failed(self) -> usize {
        self.failed
    }

    #[must_use]
    pub(crate) const fn unavailable(self) -> usize {
        self.unavailable
    }

    #[must_use]
    pub(crate) const fn skipped(self) -> usize {
        self.skipped
    }

    #[must_use]
    pub(crate) const fn disputed(self) -> usize {
        self.disputed
    }

    #[must_use]
    pub(crate) const fn is_success(self) -> bool {
        self.selected > 0
            && self.passed == self.selected
            && self.failed == 0
            && self.unavailable == 0
            && self.skipped == 0
            && self.disputed == 0
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AutomatedEvidenceReport {
    target: ExecutionTarget,
    catalog_digest: EvidenceDigest,
    scenarios: Vec<AutomatedScenarioEvidenceRecord>,
    summary: AutomatedEvidenceSummary,
    run_failures: Vec<AutomatedRunFailure>,
}

impl AutomatedEvidenceReport {
    pub(crate) fn new(
        target: ExecutionTarget,
        catalog_digest: EvidenceDigest,
        expected_execution_ids: BTreeSet<ScenarioExecutionId>,
        mut scenarios: Vec<AutomatedScenarioEvidenceRecord>,
        mut run_failures: Vec<AutomatedRunFailure>,
    ) -> Result<Self, String> {
        if !target.is_automated() {
            return Err("automated evidence report requires an automated target".to_owned());
        }
        if expected_execution_ids.is_empty() {
            return Err(format!(
                "{target} evidence report has an empty target inventory"
            ));
        }
        for scenario in &scenarios {
            if !target.matches(scenario.authority.metadata()) {
                return Err(format!(
                    "execution identity `{}` is outside report target `{target}`",
                    scenario.execution_id()
                ));
            }
        }
        scenarios.sort_by(|left, right| left.execution_id().cmp(right.execution_id()));
        for pair in scenarios.windows(2) {
            if pair[0].execution_id() == pair[1].execution_id() {
                return Err(format!(
                    "duplicate scenario evidence for execution identity `{}`",
                    pair[0].execution_id()
                ));
            }
        }
        let actual_execution_ids = scenarios
            .iter()
            .map(|scenario| scenario.execution_id().clone())
            .collect::<BTreeSet<_>>();
        if actual_execution_ids != expected_execution_ids {
            let missing = expected_execution_ids
                .difference(&actual_execution_ids)
                .map(ToString::to_string)
                .collect::<Vec<_>>();
            let unexpected = actual_execution_ids
                .difference(&expected_execution_ids)
                .map(ToString::to_string)
                .collect::<Vec<_>>();
            return Err(format!(
                "{target} evidence report does not exactly match its reviewed target inventory; \
                 missing={missing:?}, unexpected={unexpected:?}"
            ));
        }
        run_failures.sort_by(|left, right| {
            (left.code().as_str(), left.diagnostic())
                .cmp(&(right.code().as_str(), right.diagnostic()))
        });
        for pair in run_failures.windows(2) {
            if pair[0] == pair[1] {
                return Err(format!(
                    "{target} evidence report repeats run failure `{}`: {}",
                    pair[0].code().as_str(),
                    pair[0].diagnostic()
                ));
            }
        }
        let summary = AutomatedEvidenceSummary::from_records(&scenarios);
        Ok(Self {
            target,
            catalog_digest,
            scenarios,
            summary,
            run_failures,
        })
    }

    #[must_use]
    pub const fn target(&self) -> ExecutionTarget {
        self.target
    }

    #[must_use]
    pub const fn catalog_digest(&self) -> &EvidenceDigest {
        &self.catalog_digest
    }

    #[must_use]
    pub(crate) fn scenarios(&self) -> &[AutomatedScenarioEvidenceRecord] {
        &self.scenarios
    }

    #[must_use]
    pub(crate) const fn summary(&self) -> AutomatedEvidenceSummary {
        self.summary
    }

    #[must_use]
    pub(crate) fn run_failures(&self) -> &[AutomatedRunFailure] {
        &self.run_failures
    }

    pub fn record_run_failure(
        &mut self,
        code: impl Into<String>,
        diagnostic: impl Into<String>,
    ) -> Result<(), String> {
        let failure = AutomatedRunFailure::new(code, diagnostic)?;
        if self.run_failures.contains(&failure) {
            return Err(format!(
                "{} evidence report repeats run failure `{}`: {}",
                self.target,
                failure.code().as_str(),
                failure.diagnostic()
            ));
        }
        self.run_failures.push(failure);
        self.run_failures.sort_by(|left, right| {
            (left.code().as_str(), left.diagnostic())
                .cmp(&(right.code().as_str(), right.diagnostic()))
        });
        Ok(())
    }

    #[must_use]
    pub const fn is_success(&self) -> bool {
        self.summary.is_success() && self.run_failures.is_empty()
    }

    /// Why the run is not a success: one line for each run failure and for
    /// each failure of every scenario that did not pass. Steps only record
    /// observations, so a scenario can fail with every step shown as passed;
    /// these lines are what a runner prints to say why.
    #[must_use]
    pub fn failure_lines(&self) -> Vec<String> {
        let mut lines = self
            .run_failures
            .iter()
            .map(|failure| {
                format!(
                    "run failure `{}`: {}",
                    failure.code().as_str(),
                    failure.diagnostic()
                )
            })
            .collect::<Vec<_>>();
        for scenario in &self.scenarios {
            let outcome = scenario.outcome.outcome();
            if outcome == ScenarioOutcome::Passed {
                continue;
            }
            let id = scenario.execution_id();
            let failures = scenario.outcome.failures();
            if failures.is_empty() {
                lines.push(format!("scenario `{id}` {outcome}"));
            }
            lines.extend(
                failures
                    .iter()
                    .map(|failure| format!("scenario `{id}` {outcome}: {failure}")),
            );
        }
        lines
    }
}

impl AutomatedScenarioEvidenceRecord {
    pub(crate) fn from_runtime(
        authority: &ScenarioEvidenceAuthority,
        fixture: Option<FixtureIdentity>,
        outcome: ScenarioOutcomeEvidence,
    ) -> Result<Self, String> {
        if outcome.execution_id() != authority.execution_id() {
            return Err(format!(
                "scenario outcome identity `{}` does not match authority `{}`",
                outcome.execution_id(),
                authority.execution_id()
            ));
        }
        if outcome.authority_digest() != authority.digest() {
            return Err(format!(
                "scenario outcome authority digest does not match execution `{}`",
                authority.execution_id()
            ));
        }
        Ok(Self {
            authority: ScenarioAuthorityRecord::from_authority(authority),
            fixture,
            outcome: outcome.into_record(),
        })
    }

    #[must_use]
    pub(crate) const fn execution_id(&self) -> &ScenarioExecutionId {
        self.authority.execution_id()
    }

    #[must_use]
    pub(crate) const fn authority(&self) -> &ScenarioAuthorityRecord {
        &self.authority
    }

    #[must_use]
    pub(crate) const fn fixture(&self) -> Option<&FixtureIdentity> {
        self.fixture.as_ref()
    }

    #[must_use]
    pub(crate) const fn outcome_record(&self) -> &ScenarioOutcomeRecord {
        &self.outcome
    }

    #[must_use]
    pub(crate) const fn outcome(&self) -> ScenarioOutcome {
        self.outcome.outcome()
    }
}
