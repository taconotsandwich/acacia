use acacia_validation::{
    EvidenceDefinitionId, EvidenceDigest, NegativeControlId, OracleClass, OracleId,
    OracleIndependence, RequirementCriticality, RequirementId,
};
use serde::{Deserialize, Serialize};

use crate::{
    InstalledAdapterReport, InstalledClockControl, InstalledRandomnessControl, ScenarioOutcome,
    evidence::AutomatedScenarioEvidenceRecord,
};

use super::{
    capability::WireCapabilityDecision,
    control::WireNegativeControl,
    failure::{WireScenarioFailure, WireStepKind, WireStepPhase},
    fixture::{WireArtifact, WireFixture},
    observation::{WireRawObservation, WireValidatedObservation},
    scalar::{
        WireAdapter, WireAutomationMode, WireCapability, WireDeclaredClock, WireDeclaredRandomness,
        WireDuration, WireEnvironment, WirePlatformTarget, WireReviewStatus, WireScalarError,
        WireTarget, canonical_relative_path, usize_u64,
    },
};

mod teardown;
mod validation;
pub(in crate::evidence::format::wire) use teardown::{WireTeardown, WireTeardownNotStartedReason};

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WireExecutionIdentity {
    pub(super) scenario_id: String,
    pub(super) case_id: Option<String>,
}

impl WireExecutionIdentity {
    pub(super) fn from_execution_id(value: &crate::ScenarioExecutionId) -> Self {
        Self {
            scenario_id: value.scenario_id().as_str().to_owned(),
            case_id: value.case_id().map(|case| case.as_str().to_owned()),
        }
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        crate::GherkinScenarioId::parse(&self.scenario_id)
            .map_err(|error| format!("invalid scenario execution ID: {error}"))?;
        if let Some(case_id) = &self.case_id {
            crate::ScenarioCaseId::parse(case_id)
                .map_err(|error| format!("invalid scenario case ID: {error}"))?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WireScenarioMetadata {
    pub(super) execution: WireExecutionIdentity,
    pub(super) case_row_ordinal: Option<u64>,
    pub(super) reviewed_source_path: String,
    pub(super) source_line: u64,
    pub(super) feature: String,
    pub(super) scenario: String,
    pub(super) requirement_id: RequirementId,
    pub(super) criticality: RequirementCriticality,
    pub(super) oracle_class: OracleClass,
    pub(super) oracle_independence: OracleIndependence,
    pub(super) automation: WireAutomationMode,
    pub(super) environment: WireEnvironment,
    pub(super) platform_target: Option<WirePlatformTarget>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WireScenarioAuthority {
    pub(super) evidence_id: EvidenceDefinitionId,
    pub(super) oracle_id: OracleId,
    pub(super) oracle_observation_ids: Vec<String>,
    pub(super) negative_control_ids: Vec<NegativeControlId>,
    pub(super) catalog_digest: EvidenceDigest,
    pub(super) policy_digest: EvidenceDigest,
    pub(super) review_status: WireReviewStatus,
    pub(super) reviewed_source_digest: EvidenceDigest,
    pub(super) feature_corpus_digest: EvidenceDigest,
    pub(super) fixture_inventory_digest: EvidenceDigest,
    pub(super) authority_digest: EvidenceDigest,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WireDeclaredControls {
    pub(super) clock: WireDeclaredClock,
    pub(super) randomness: WireDeclaredRandomness,
    pub(super) adapters: Vec<WireAdapter>,
    pub(super) capabilities: Vec<WireCapability>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub(super) enum WireInstalledClock {
    None,
    FixedSeconds { seconds_bits: u32 },
    Wall,
}

impl From<InstalledClockControl> for WireInstalledClock {
    fn from(value: InstalledClockControl) -> Self {
        match value {
            InstalledClockControl::None => Self::None,
            InstalledClockControl::FixedSeconds { seconds_bits } => {
                Self::FixedSeconds { seconds_bits }
            }
            InstalledClockControl::Wall => Self::Wall,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    content = "seed",
    rename_all = "kebab-case",
    deny_unknown_fields
)]
pub(super) enum WireInstalledRandomness {
    None,
    Seed(u64),
}

impl From<InstalledRandomnessControl> for WireInstalledRandomness {
    fn from(value: InstalledRandomnessControl) -> Self {
        match value {
            InstalledRandomnessControl::None => Self::None,
            InstalledRandomnessControl::Seed(seed) => Self::Seed(seed),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WireInstalledAdapter {
    pub(super) adapter: WireAdapter,
    pub(super) clock: WireInstalledClock,
    pub(super) randomness: WireInstalledRandomness,
}

impl WireInstalledAdapter {
    fn from_report(value: &InstalledAdapterReport) -> Self {
        Self {
            adapter: value.adapter().into(),
            clock: value.clock().into(),
            randomness: value.randomness().into(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WireScenarioSkip {
    pub(super) phase: WireStepPhase,
    pub(super) step_kind: WireStepKind,
    pub(super) source_line: u64,
    pub(super) text: String,
    pub(super) reason: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum WireScenarioOutcome {
    Passed,
    Failed,
    Unavailable,
    Skipped,
    Disputed,
}

impl From<ScenarioOutcome> for WireScenarioOutcome {
    fn from(value: ScenarioOutcome) -> Self {
        match value {
            ScenarioOutcome::Passed => Self::Passed,
            ScenarioOutcome::Failed => Self::Failed,
            ScenarioOutcome::Unavailable => Self::Unavailable,
            ScenarioOutcome::Skipped => Self::Skipped,
            ScenarioOutcome::Disputed => Self::Disputed,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WireScenarioExecution {
    pub(super) installed_adapters: Vec<WireInstalledAdapter>,
    pub(super) capability_decisions: Vec<WireCapabilityDecision>,
    pub(super) raw_observations: Vec<WireRawObservation>,
    pub(super) validated_observations: Vec<WireValidatedObservation>,
    pub(super) artifacts: Vec<WireArtifact>,
    pub(super) negative_controls: Vec<WireNegativeControl>,
    pub(super) failures: Vec<WireScenarioFailure>,
    pub(super) skips: Vec<WireScenarioSkip>,
    pub(super) attempt: u32,
    pub(super) duration: WireDuration,
    pub(super) teardown: WireTeardown,
    pub(super) outcome: WireScenarioOutcome,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WireScenarioBody {
    pub(super) metadata: WireScenarioMetadata,
    pub(super) authority: WireScenarioAuthority,
    pub(super) fixture: Option<WireFixture>,
    pub(super) declared_controls: WireDeclaredControls,
    pub(super) execution: WireScenarioExecution,
}

impl WireScenarioBody {
    pub(super) fn from_record(
        value: &AutomatedScenarioEvidenceRecord,
        catalog_digest: &EvidenceDigest,
        fixture_inventory_digest: &EvidenceDigest,
    ) -> Result<Self, String> {
        let authority = value.authority();
        let metadata = authority.metadata();
        let execution_id = authority.execution_id();
        let case_row_ordinal = match execution_id.case_id() {
            Some(case_id) => Some(
                metadata
                    .cases
                    .iter()
                    .find(|candidate| candidate.case_id() == case_id)
                    .ok_or_else(|| {
                        format!("execution `{execution_id}` has no reviewed case metadata")
                    })
                    .and_then(|case| {
                        usize_u64(case.row_ordinal(), "scenario case row ordinal")
                            .map_err(|error| error.to_string())
                    })?,
            ),
            None => None,
        };
        let outcome = value.outcome_record();
        Ok(Self {
            metadata: WireScenarioMetadata {
                execution: WireExecutionIdentity::from_execution_id(execution_id),
                case_row_ordinal,
                reviewed_source_path: canonical_relative_path(
                    authority.reviewed_source_path(),
                    "reviewed scenario source",
                )
                .map_err(|error| error.to_string())?,
                source_line: usize_u64(metadata.source_line, "scenario source line")
                    .map_err(|error| error.to_string())?,
                feature: metadata.feature.clone(),
                scenario: metadata.scenario.clone(),
                requirement_id: metadata.requirement_id.clone(),
                criticality: metadata.criticality,
                oracle_class: metadata.oracle_class,
                oracle_independence: metadata.oracle_independence,
                automation: metadata.automation.into(),
                environment: metadata.environment.into(),
                platform_target: metadata.platform_target.map(Into::into),
            },
            authority: WireScenarioAuthority {
                evidence_id: authority.evidence_id().clone(),
                oracle_id: authority.oracle_id().clone(),
                oracle_observation_ids: authority
                    .oracle_observation_ids()
                    .iter()
                    .map(|id| id.as_str().to_owned())
                    .collect(),
                negative_control_ids: authority.negative_control_ids().to_vec(),
                catalog_digest: catalog_digest.clone(),
                policy_digest: authority.policy_digest().clone(),
                review_status: authority.review_status().into(),
                reviewed_source_digest: authority.reviewed_source_digest().clone(),
                feature_corpus_digest: authority.feature_corpus_digest().clone(),
                fixture_inventory_digest: fixture_inventory_digest.clone(),
                authority_digest: authority.authority_digest().clone(),
            },
            fixture: value.fixture().map(WireFixture::from_identity),
            declared_controls: WireDeclaredControls {
                clock: metadata.clock.into(),
                randomness: metadata.randomness.into(),
                adapters: metadata.adapters.iter().copied().map(Into::into).collect(),
                capabilities: metadata
                    .capabilities
                    .iter()
                    .copied()
                    .map(Into::into)
                    .collect(),
            },
            execution: WireScenarioExecution {
                installed_adapters: outcome
                    .installed_adapters()
                    .iter()
                    .map(WireInstalledAdapter::from_report)
                    .collect(),
                capability_decisions: outcome
                    .capability_decisions()
                    .iter()
                    .map(WireCapabilityDecision::from_evidence)
                    .collect::<Result<Vec<WireCapabilityDecision>, WireScalarError>>()
                    .map_err(|error: WireScalarError| error.to_string())?,
                raw_observations: outcome
                    .raw_observations()
                    .iter()
                    .map(WireRawObservation::from_observed)
                    .collect(),
                validated_observations: outcome
                    .observations()
                    .iter()
                    .map(WireValidatedObservation::from_typed)
                    .collect(),
                artifacts: outcome
                    .artifacts()
                    .artifacts()
                    .map(WireArtifact::from_artifact)
                    .collect(),
                negative_controls: outcome
                    .negative_controls()
                    .iter()
                    .map(WireNegativeControl::from_evidence)
                    .collect(),
                failures: outcome
                    .failures()
                    .iter()
                    .map(WireScenarioFailure::from_failure)
                    .collect::<Result<Vec<WireScenarioFailure>, WireScalarError>>()
                    .map_err(|error: WireScalarError| error.to_string())?,
                skips: outcome
                    .skips()
                    .iter()
                    .map(|skip: &crate::ScenarioSkip| {
                        Ok(WireScenarioSkip {
                            phase: skip.phase().into(),
                            step_kind: skip.kind().into(),
                            source_line: usize_u64(
                                skip.source_line().get(),
                                "skipped step source line",
                            )?,
                            text: skip.text().to_owned(),
                            reason: skip.reason().to_owned(),
                        })
                    })
                    .collect::<Result<Vec<WireScenarioSkip>, WireScalarError>>()
                    .map_err(|error: WireScalarError| error.to_string())?,
                attempt: outcome.attempt(),
                duration: WireDuration::from_duration(outcome.duration()),
                teardown: WireTeardown::from_evidence(outcome.teardown())
                    .map_err(|error| error.to_string())?,
                outcome: outcome.outcome().into(),
            },
        })
    }

    pub(super) fn validate(&self, target: &WireTarget) -> Result<(), String> {
        validation::validate_body(self, target)
    }

    #[cfg(test)]
    pub(super) fn forge_requirement_for_qualification_test(
        &mut self,
        requirement_id: RequirementId,
    ) {
        self.metadata.requirement_id = requirement_id;
        self.authority.authority_digest = validation::recomputed_authority_digest(
            &self.metadata,
            &self.declared_controls,
            &self.authority,
        );
    }
}
