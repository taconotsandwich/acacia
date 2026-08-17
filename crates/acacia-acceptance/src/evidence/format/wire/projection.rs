use std::time::Duration;

use acacia_validation::{
    EvidenceDefinitionId, EvidenceDigest, NegativeControlId, OracleClass, OracleId,
    OracleIndependence, RequirementCriticality, RequirementId, RunProvenance,
};

use crate::{
    ArtifactLogicalPath, ArtifactMediaType, ClockControl, ExecutionTarget, FixtureSourceKind,
    GherkinScenarioId, InstalledClockControl, InstalledRandomnessControl, RandomnessControl,
    ScenarioAdapter, ScenarioArtifactId, ScenarioCapability, ScenarioCaseId, ScenarioExecutionId,
    ScenarioReviewStatus, ScenarioStepKind, ScenarioStepPhase, ScenarioTeardownFailure,
    ScenarioTeardownNotStartedKind, ScenarioTeardownObservation, ScenarioTeardownPhase,
    ScenarioTeardownPhaseReport,
};

use super::{
    document::{WireBinding, WireCompletion, WireRun, WireSubject},
    scalar::{WireAdapter, WireDeclaredClock, WireDeclaredRandomness, WireReviewStatus},
    scenario::{
        WireDeclaredControls, WireInstalledAdapter, WireInstalledClock, WireInstalledRandomness,
        WireScenarioAuthority, WireScenarioBody, WireScenarioExecution, WireScenarioMetadata,
        WireScenarioOutcome, WireScenarioSkip, WireTeardown, WireTeardownNotStartedReason,
    },
};

mod capability;
mod control;
mod failure;
mod observation;
mod storage;

pub(super) use storage::{artifact, fixture, fixture_source};

pub(crate) use capability::QualificationCapabilityDecision;
pub(crate) use control::{QualificationMutationSource, QualificationNegativeControl};
pub(crate) use failure::QualificationScenarioFailure;
pub(crate) use observation::{
    QualificationObservationContract, QualificationRawObservation,
    QualificationValidatedObservation,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct QualificationSubject {
    pub(crate) target: ExecutionTarget,
    pub(crate) closed_catalog_digest: EvidenceDigest,
    pub(crate) executable_digest: EvidenceDigest,
    pub(crate) feature_corpus_digest: EvidenceDigest,
    pub(crate) fixture_inventory_digest: EvidenceDigest,
    pub(crate) repository_revision: String,
    pub(crate) subject_digest: EvidenceDigest,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct QualificationScenarioMetadata {
    pub(crate) execution_id: ScenarioExecutionId,
    pub(crate) case_row_ordinal: Option<u64>,
    pub(crate) reviewed_source_path: String,
    pub(crate) source_line: u64,
    pub(crate) feature: String,
    pub(crate) scenario: String,
    pub(crate) requirement_id: RequirementId,
    pub(crate) criticality: RequirementCriticality,
    pub(crate) oracle_class: OracleClass,
    pub(crate) oracle_independence: OracleIndependence,
    pub(crate) target: ExecutionTarget,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct QualificationScenarioAuthority {
    pub(crate) evidence_id: EvidenceDefinitionId,
    pub(crate) oracle_id: OracleId,
    pub(crate) oracle_observation_ids: Vec<crate::ObservationId>,
    pub(crate) negative_control_ids: Vec<NegativeControlId>,
    pub(crate) catalog_digest: EvidenceDigest,
    pub(crate) policy_digest: EvidenceDigest,
    pub(crate) review_status: ScenarioReviewStatus,
    pub(crate) reviewed_source_digest: EvidenceDigest,
    pub(crate) feature_corpus_digest: EvidenceDigest,
    pub(crate) fixture_inventory_digest: EvidenceDigest,
    pub(crate) authority_digest: EvidenceDigest,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct QualificationBytes {
    pub(crate) declared_length: u64,
    pub(crate) digest: EvidenceDigest,
    pub(crate) bytes: Vec<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct QualificationFixtureFile {
    pub(crate) relative_path: String,
    pub(crate) permission_mode: u32,
    pub(crate) content: QualificationBytes,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct QualificationFixture {
    pub(crate) name: String,
    pub(crate) source_kind: FixtureSourceKind,
    pub(crate) source_digest: EvidenceDigest,
    pub(crate) files: Vec<QualificationFixtureFile>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct QualificationArtifact {
    pub(crate) artifact_id: ScenarioArtifactId,
    pub(crate) logical_path: ArtifactLogicalPath,
    pub(crate) media_type: ArtifactMediaType,
    pub(crate) content: QualificationBytes,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct QualificationDeclaredControls {
    pub(crate) clock: ClockControl,
    pub(crate) randomness: RandomnessControl,
    pub(crate) adapters: Vec<ScenarioAdapter>,
    pub(crate) capabilities: Vec<ScenarioCapability>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct QualificationInstalledAdapter {
    pub(crate) adapter: ScenarioAdapter,
    pub(crate) clock: InstalledClockControl,
    pub(crate) randomness: InstalledRandomnessControl,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct QualificationScenarioSkip {
    pub(crate) phase: ScenarioStepPhase,
    pub(crate) step_kind: ScenarioStepKind,
    pub(crate) source_line: u64,
    pub(crate) text: String,
    pub(crate) reason: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum QualificationTeardown {
    Completed {
        phases: Vec<ScenarioTeardownPhaseReport>,
    },
    NotStarted {
        reason: ScenarioTeardownNotStartedKind,
        capability_decisions: Vec<QualificationCapabilityDecision>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct QualificationScenarioExecution {
    pub(crate) installed_adapters: Vec<QualificationInstalledAdapter>,
    pub(crate) capability_decisions: Vec<QualificationCapabilityDecision>,
    pub(crate) raw_observations: Vec<QualificationRawObservation>,
    pub(crate) validated_observations: Vec<QualificationValidatedObservation>,
    pub(crate) artifacts: Vec<QualificationArtifact>,
    pub(crate) negative_controls: Vec<QualificationNegativeControl>,
    pub(crate) failures: Vec<QualificationScenarioFailure>,
    pub(crate) skips: Vec<QualificationScenarioSkip>,
    pub(crate) attempt: u32,
    pub(crate) duration: Duration,
    pub(crate) teardown: QualificationTeardown,
    pub(crate) outcome: crate::ScenarioOutcome,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct QualificationScenario {
    pub(crate) scenario_digest: EvidenceDigest,
    pub(crate) metadata: QualificationScenarioMetadata,
    pub(crate) authority: QualificationScenarioAuthority,
    pub(crate) fixture: Option<QualificationFixture>,
    pub(crate) declared_controls: QualificationDeclaredControls,
    pub(crate) execution: QualificationScenarioExecution,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct QualificationOutcomeCounts {
    pub(crate) selected: u64,
    pub(crate) passed: u64,
    pub(crate) failed: u64,
    pub(crate) unavailable: u64,
    pub(crate) skipped: u64,
    pub(crate) disputed: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct QualificationRunFailure {
    pub(crate) code: crate::HarnessContractCode,
    pub(crate) diagnostic: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct QualificationRun {
    pub(crate) run_digest: EvidenceDigest,
    pub(crate) invocation_id: String,
    pub(crate) payload_digest: EvidenceDigest,
    pub(crate) executor: String,
    pub(crate) environment: String,
    pub(crate) provenance: RunProvenance,
}

impl QualificationRun {
    pub(crate) fn matches_identity(&self, identity: &acacia_validation::RunIdentity) -> bool {
        self.run_digest == *identity.id()
            && self.invocation_id == identity.invocation_id()
            && self.payload_digest == *identity.subject_digest()
            && self.executor == identity.executor()
            && self.environment == identity.environment()
            && self.provenance == *identity.provenance()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct AutomatedQualificationProjection {
    pub(crate) subject: QualificationSubject,
    pub(crate) scenarios: Vec<QualificationScenario>,
    pub(crate) outcome_counts: QualificationOutcomeCounts,
    pub(crate) run_failures: Vec<QualificationRunFailure>,
    pub(crate) run: QualificationRun,
    pub(crate) payload_digest: EvidenceDigest,
    pub(crate) binding_run_digest: EvidenceDigest,
    pub(crate) binding_digest: EvidenceDigest,
}

impl AutomatedQualificationProjection {
    pub(super) fn from_wire(
        subject: &WireSubject,
        scenarios: Vec<(&EvidenceDigest, &WireScenarioBody)>,
        completion: &WireCompletion,
        run: &WireRun,
        binding: &WireBinding,
    ) -> Result<Self, String> {
        Ok(Self {
            subject: QualificationSubject {
                target: subject.target.to_domain(),
                closed_catalog_digest: subject.closed_catalog_digest.clone(),
                executable_digest: subject.executable_digest.clone(),
                feature_corpus_digest: subject.feature_corpus_digest.clone(),
                fixture_inventory_digest: subject.fixture_inventory_digest.clone(),
                repository_revision: subject.repository_revision.clone(),
                subject_digest: subject.subject_digest.clone(),
            },
            scenarios: scenarios
                .into_iter()
                .map(|(digest, body)| scenario(digest, body))
                .collect::<Result<_, _>>()?,
            outcome_counts: QualificationOutcomeCounts {
                selected: completion.counts.selected,
                passed: completion.counts.passed,
                failed: completion.counts.failed,
                unavailable: completion.counts.unavailable,
                skipped: completion.counts.skipped,
                disputed: completion.counts.disputed,
            },
            run_failures: completion
                .run_failures
                .iter()
                .map(|failure| {
                    Ok(QualificationRunFailure {
                        code: crate::HarnessContractCode::parse(&failure.code)
                            .map_err(|error| error.to_string())?,
                        diagnostic: failure.diagnostic.clone(),
                    })
                })
                .collect::<Result<_, String>>()?,
            run: QualificationRun {
                run_digest: run.run_digest.clone(),
                invocation_id: run.invocation_id.clone(),
                payload_digest: run.payload_digest.clone(),
                executor: run.executor.clone(),
                environment: run.environment.clone(),
                provenance: run.provenance.clone(),
            },
            payload_digest: binding.payload_digest.clone(),
            binding_run_digest: binding.run_digest.clone(),
            binding_digest: binding.binding_digest.clone(),
        })
    }

    pub(crate) fn is_success(&self) -> bool {
        self.outcome_counts.selected > 0
            && self.outcome_counts.passed == self.outcome_counts.selected
            && self.outcome_counts.failed == 0
            && self.outcome_counts.unavailable == 0
            && self.outcome_counts.skipped == 0
            && self.outcome_counts.disputed == 0
            && self.run_failures.is_empty()
    }

    pub(crate) fn marker(&self) -> String {
        format!(
            "{} selected={} passed={} failed={} unavailable={} skipped={} disputed={} \
             run_failures={} binding={}",
            crate::FINAL_MARKER,
            self.outcome_counts.selected,
            self.outcome_counts.passed,
            self.outcome_counts.failed,
            self.outcome_counts.unavailable,
            self.outcome_counts.skipped,
            self.outcome_counts.disputed,
            self.run_failures.len(),
            self.binding_digest,
        )
    }
}

fn scenario(
    digest: &EvidenceDigest,
    body: &WireScenarioBody,
) -> Result<QualificationScenario, String> {
    Ok(QualificationScenario {
        scenario_digest: digest.clone(),
        metadata: metadata(&body.metadata)?,
        authority: authority(&body.authority)?,
        fixture: body.fixture.as_ref().map(fixture).transpose()?,
        declared_controls: declared_controls(&body.declared_controls)?,
        execution: execution(&body.execution)?,
    })
}

fn metadata(value: &WireScenarioMetadata) -> Result<QualificationScenarioMetadata, String> {
    Ok(QualificationScenarioMetadata {
        execution_id: execution_id(
            &value.execution.scenario_id,
            value.execution.case_id.as_deref(),
        )?,
        case_row_ordinal: value.case_row_ordinal,
        reviewed_source_path: value.reviewed_source_path.clone(),
        source_line: value.source_line,
        feature: value.feature.clone(),
        scenario: value.scenario.clone(),
        requirement_id: value.requirement_id.clone(),
        criticality: value.criticality,
        oracle_class: value.oracle_class,
        oracle_independence: value.oracle_independence,
        target: super::scalar::WireTarget {
            automation: value.automation,
            environment: value.environment,
            platform_target: value.platform_target,
        }
        .to_domain(),
    })
}

fn authority(value: &WireScenarioAuthority) -> Result<QualificationScenarioAuthority, String> {
    Ok(QualificationScenarioAuthority {
        evidence_id: value.evidence_id.clone(),
        oracle_id: value.oracle_id.clone(),
        oracle_observation_ids: value
            .oracle_observation_ids
            .iter()
            .map(|id| observation::observation_id(id))
            .collect::<Result<_, _>>()?,
        negative_control_ids: value.negative_control_ids.clone(),
        catalog_digest: value.catalog_digest.clone(),
        policy_digest: value.policy_digest.clone(),
        review_status: review_status(value.review_status),
        reviewed_source_digest: value.reviewed_source_digest.clone(),
        feature_corpus_digest: value.feature_corpus_digest.clone(),
        fixture_inventory_digest: value.fixture_inventory_digest.clone(),
        authority_digest: value.authority_digest.clone(),
    })
}

fn declared_controls(
    value: &WireDeclaredControls,
) -> Result<QualificationDeclaredControls, String> {
    Ok(QualificationDeclaredControls {
        clock: declared_clock(value.clock)?,
        randomness: match value.randomness {
            WireDeclaredRandomness::None => RandomnessControl::None,
            WireDeclaredRandomness::Seed(seed) => RandomnessControl::Seed(seed),
        },
        adapters: value.adapters.iter().copied().map(adapter).collect(),
        capabilities: value
            .capabilities
            .iter()
            .copied()
            .map(capability::capability)
            .collect(),
    })
}

fn execution(value: &WireScenarioExecution) -> Result<QualificationScenarioExecution, String> {
    Ok(QualificationScenarioExecution {
        installed_adapters: value
            .installed_adapters
            .iter()
            .map(installed_adapter)
            .collect(),
        capability_decisions: value
            .capability_decisions
            .iter()
            .map(capability::decision)
            .collect(),
        raw_observations: value
            .raw_observations
            .iter()
            .map(observation::raw)
            .collect::<Result<_, _>>()?,
        validated_observations: value
            .validated_observations
            .iter()
            .map(observation::validated)
            .collect::<Result<_, _>>()?,
        artifacts: value
            .artifacts
            .iter()
            .map(artifact)
            .collect::<Result<_, _>>()?,
        negative_controls: value
            .negative_controls
            .iter()
            .map(control::negative_control)
            .collect::<Result<_, _>>()?,
        failures: value
            .failures
            .iter()
            .map(failure::scenario_failure)
            .collect::<Result<_, _>>()?,
        skips: value.skips.iter().map(skip).collect(),
        attempt: value.attempt,
        duration: Duration::new(value.duration.seconds, value.duration.nanoseconds),
        teardown: teardown(&value.teardown)?,
        outcome: outcome(value.outcome),
    })
}

fn installed_adapter(value: &WireInstalledAdapter) -> QualificationInstalledAdapter {
    QualificationInstalledAdapter {
        adapter: adapter(value.adapter),
        clock: match value.clock {
            WireInstalledClock::None => InstalledClockControl::None,
            WireInstalledClock::FixedSeconds { seconds_bits } => {
                InstalledClockControl::FixedSeconds { seconds_bits }
            }
            WireInstalledClock::Wall => InstalledClockControl::Wall,
        },
        randomness: match value.randomness {
            WireInstalledRandomness::None => InstalledRandomnessControl::None,
            WireInstalledRandomness::Seed(seed) => InstalledRandomnessControl::Seed(seed),
        },
    }
}

fn skip(value: &WireScenarioSkip) -> QualificationScenarioSkip {
    QualificationScenarioSkip {
        phase: failure::step_phase(value.phase),
        step_kind: failure::step_kind(value.step_kind),
        source_line: value.source_line,
        text: value.text.clone(),
        reason: value.reason.clone(),
    }
}

fn teardown(value: &WireTeardown) -> Result<QualificationTeardown, String> {
    Ok(match value {
        WireTeardown::Completed { phases } => QualificationTeardown::Completed {
            phases: phases
                .iter()
                .map(|phase| {
                    let domain_phase = teardown_phase(&phase.phase)?;
                    Ok(ScenarioTeardownPhaseReport {
                        phase: domain_phase,
                        observations: phase
                            .observations
                            .iter()
                            .map(|observation| ScenarioTeardownObservation {
                                phase: domain_phase,
                                resource: observation.resource.clone(),
                                detail: observation.detail.clone(),
                            })
                            .collect(),
                        failures: phase
                            .failures
                            .iter()
                            .map(|failure| ScenarioTeardownFailure {
                                phase: domain_phase,
                                resource: failure.resource.clone(),
                                message: failure.message.clone(),
                            })
                            .collect(),
                    })
                })
                .collect::<Result<_, String>>()?,
        },
        WireTeardown::NotStarted {
            reason,
            capability_decisions,
        } => QualificationTeardown::NotStarted {
            reason: teardown_not_started(*reason),
            capability_decisions: capability_decisions
                .iter()
                .map(capability::decision)
                .collect(),
        },
    })
}

pub(super) fn execution_id(
    scenario_id: &str,
    case_id: Option<&str>,
) -> Result<ScenarioExecutionId, String> {
    let scenario_id = GherkinScenarioId::parse(scenario_id).map_err(|error| error.to_string())?;
    Ok(match case_id {
        Some(case_id) => ScenarioExecutionId::outline(
            scenario_id,
            ScenarioCaseId::parse(case_id).map_err(|error| error.to_string())?,
        ),
        None => ScenarioExecutionId::ordinary(scenario_id),
    })
}

fn declared_clock(value: WireDeclaredClock) -> Result<ClockControl, String> {
    Ok(match value {
        WireDeclaredClock::None => ClockControl::None,
        WireDeclaredClock::Fixed {
            numerator,
            denominator,
        } => ClockControl::Fixed(crate::FixedTimestep::parse(&format!(
            "{numerator}/{denominator}"
        ))?),
        WireDeclaredClock::Wall => ClockControl::Wall,
    })
}

pub(super) const fn adapter(value: WireAdapter) -> ScenarioAdapter {
    match value {
        WireAdapter::RuntimePlay => ScenarioAdapter::RuntimePlay,
        WireAdapter::NavigationQuery => ScenarioAdapter::NavigationQuery,
        WireAdapter::PersistenceStore => ScenarioAdapter::PersistenceStore,
        WireAdapter::InputFrame => ScenarioAdapter::InputFrame,
        WireAdapter::SemanticUi => ScenarioAdapter::SemanticUi,
        WireAdapter::AssetServer => ScenarioAdapter::AssetServer,
        WireAdapter::EditorSession => ScenarioAdapter::EditorSession,
        WireAdapter::EditorNdjsonProcess => ScenarioAdapter::EditorNdjsonProcess,
        WireAdapter::EditorUi => ScenarioAdapter::EditorUi,
        WireAdapter::ImportProcess => ScenarioAdapter::ImportProcess,
        WireAdapter::CargoProcess => ScenarioAdapter::CargoProcess,
        WireAdapter::CliProcess => ScenarioAdapter::CliProcess,
        WireAdapter::Loopback => ScenarioAdapter::Loopback,
        WireAdapter::ManagedCoreclr => ScenarioAdapter::ManagedCoreclr,
        WireAdapter::ManagedNativeaot => ScenarioAdapter::ManagedNativeaot,
        WireAdapter::GpuReadback => ScenarioAdapter::GpuReadback,
        WireAdapter::PlatformBuild => ScenarioAdapter::PlatformBuild,
    }
}

fn review_status(value: WireReviewStatus) -> ScenarioReviewStatus {
    match value {
        WireReviewStatus::Approved => ScenarioReviewStatus::Approved,
        WireReviewStatus::Disputed => ScenarioReviewStatus::Disputed,
    }
}

fn outcome(value: WireScenarioOutcome) -> crate::ScenarioOutcome {
    match value {
        WireScenarioOutcome::Passed => crate::ScenarioOutcome::Passed,
        WireScenarioOutcome::Failed => crate::ScenarioOutcome::Failed,
        WireScenarioOutcome::Unavailable => crate::ScenarioOutcome::Unavailable,
        WireScenarioOutcome::Skipped => crate::ScenarioOutcome::Skipped,
        WireScenarioOutcome::Disputed => crate::ScenarioOutcome::Disputed,
    }
}

pub(super) fn teardown_phase(value: &str) -> Result<ScenarioTeardownPhase, String> {
    match value {
        "exit-play" => Ok(ScenarioTeardownPhase::ExitPlay),
        "terminate-process-trees" => Ok(ScenarioTeardownPhase::TerminateProcessTrees),
        "reap-processes" => Ok(ScenarioTeardownPhase::ReapProcesses),
        "close-adapters" => Ok(ScenarioTeardownPhase::CloseAdapters),
        "remove-workspace" => Ok(ScenarioTeardownPhase::RemoveWorkspace),
        _ => Err(format!("unknown projected teardown phase `{value}`")),
    }
}

fn teardown_not_started(value: WireTeardownNotStartedReason) -> ScenarioTeardownNotStartedKind {
    match value {
        WireTeardownNotStartedReason::CapabilityUnavailable => {
            ScenarioTeardownNotStartedKind::CapabilityUnavailable
        }
        WireTeardownNotStartedReason::CapabilityFailed => {
            ScenarioTeardownNotStartedKind::CapabilityFailed
        }
        WireTeardownNotStartedReason::HarnessFailed => {
            ScenarioTeardownNotStartedKind::HarnessFailed
        }
        WireTeardownNotStartedReason::Disputed => ScenarioTeardownNotStartedKind::Disputed,
        WireTeardownNotStartedReason::Manual => ScenarioTeardownNotStartedKind::Manual,
    }
}
