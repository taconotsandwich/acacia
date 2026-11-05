use std::{collections::BTreeSet, path::Path};

use crate::{
    AutomationMode, ClockControl, InstalledAdapterReport, InstalledClockControl,
    InstalledRandomnessControl, RandomnessControl, ScenarioMetadata, ScenarioReviewStatus,
    contract::{ScenarioEvidenceAuthority, ScenarioEvidencePolicy},
    scenario::fixed_timestep_seconds,
};

use super::ScenarioOutcomeEvidenceError;
use crate::evidence::{
    CapabilityDecisionEvidence, HarnessContractCode, NegativeControlEvidence, ObservedObservation,
    ScenarioArtifactSet, ScenarioFailure, ScenarioFailureConstructionError, ScenarioSkip,
    TypedObservation,
};

pub(super) fn require_automated(
    metadata: &ScenarioMetadata,
) -> Result<(), ScenarioOutcomeEvidenceError> {
    if metadata.automation == AutomationMode::Manual {
        return Err(ScenarioOutcomeEvidenceError::ManualScenario);
    }
    Ok(())
}

pub(super) fn require_review_status(
    actual: ScenarioReviewStatus,
    expected: ScenarioReviewStatus,
) -> Result<(), ScenarioOutcomeEvidenceError> {
    if actual != expected {
        return Err(ScenarioOutcomeEvidenceError::ReviewStatusMismatch { expected, actual });
    }
    Ok(())
}

pub(super) fn reject_duplicate_adapters(
    reports: &[InstalledAdapterReport],
) -> Result<(), ScenarioOutcomeEvidenceError> {
    for pair in reports.windows(2) {
        if pair[0].adapter() == pair[1].adapter() {
            return Err(ScenarioOutcomeEvidenceError::DuplicateAdapter(
                pair[0].adapter(),
            ));
        }
    }
    Ok(())
}

pub(super) fn reject_duplicate_capabilities(
    decisions: &[CapabilityDecisionEvidence],
) -> Result<(), ScenarioOutcomeEvidenceError> {
    for pair in decisions.windows(2) {
        let left = pair[0].requirement().capability;
        if left == pair[1].requirement().capability {
            return Err(ScenarioOutcomeEvidenceError::DuplicateCapability(left));
        }
    }
    Ok(())
}

pub(super) fn reject_duplicate_controls(
    controls: &[NegativeControlEvidence],
) -> Result<(), ScenarioOutcomeEvidenceError> {
    for pair in controls.windows(2) {
        if pair[0].control_id() == pair[1].control_id() {
            return Err(ScenarioOutcomeEvidenceError::DuplicateNegativeControl(
                pair[0].control_id().clone(),
            ));
        }
    }
    Ok(())
}

pub(super) fn reject_duplicate_skips(
    skips: &[ScenarioSkip],
) -> Result<(), ScenarioOutcomeEvidenceError> {
    for (index, skip) in skips.iter().enumerate() {
        if skips[..index].iter().any(|candidate| {
            candidate.phase() == skip.phase()
                && candidate.kind() == skip.kind()
                && candidate.source_line() == skip.source_line()
                && candidate.text() == skip.text()
        }) {
            return Err(ScenarioOutcomeEvidenceError::DuplicateSkip {
                source_line: skip.source_line(),
                text: skip.text().to_owned(),
            });
        }
    }
    Ok(())
}

pub(super) fn canonicalize_observations(
    policy: &ScenarioEvidencePolicy,
    observations: &[ObservedObservation],
    artifacts: &ScenarioArtifactSet,
) -> Result<Vec<TypedObservation>, crate::ObservationSetError> {
    policy
        .observation_contract()
        .finalize(observations.to_vec(), artifacts)
        .map(|set| set.observations().to_vec())
}

pub(super) fn canonicalize_partial_observations(
    policy: &ScenarioEvidencePolicy,
    observations: &[ObservedObservation],
    artifacts: &ScenarioArtifactSet,
) -> Result<Vec<TypedObservation>, crate::ObservationSetError> {
    policy
        .observation_contract()
        .finalize_partial(observations.to_vec(), artifacts)
        .map(|set| set.observations().to_vec())
}

pub(super) fn validate_control_bindings(
    authority: &ScenarioEvidenceAuthority,
    controls: &[NegativeControlEvidence],
) -> Result<(), ScenarioOutcomeEvidenceError> {
    let policy = authority.policy();
    for evidence in controls {
        let Some(binding) = policy.negative_control_binding(evidence.control_id()) else {
            return Err(
                ScenarioOutcomeEvidenceError::NegativeControlBindingMismatch(
                    evidence.control_id().clone(),
                ),
            );
        };
        let control = binding.negative_control();
        let expected_source = policy
            .negative_control_source(evidence.control_id())
            .expect("the catalog binding was resolved above");
        let observation_matches = evidence.observation().is_none_or(|observation| {
            policy
                .observation_contract()
                .contract(evidence.observation_id())
                == Some(observation.contract())
        });
        let matches = evidence.mutation_id() == &control.mutation_id
            && evidence.oracle_id() == &control.oracle_id
            && evidence.observation_id() == binding.oracle_observation_id()
            && observation_matches
            && evidence
                .attempt()
                .matches_authority(authority, evidence.control_id())
            && evidence
                .mutation()
                .validate_current_inputs(&expected_source, evidence.attempt().digest())
                .is_ok();
        if !matches {
            return Err(
                ScenarioOutcomeEvidenceError::NegativeControlBindingMismatch(
                    evidence.control_id().clone(),
                ),
            );
        }
    }
    Ok(())
}

pub(super) fn missing_negative_controls(
    policy: &ScenarioEvidencePolicy,
    controls: &[NegativeControlEvidence],
) -> Vec<acacia_validation::NegativeControlId> {
    let observed_controls = controls
        .iter()
        .map(NegativeControlEvidence::control_id)
        .collect::<BTreeSet<_>>();
    policy
        .negative_control_bindings()
        .iter()
        .map(|binding| &binding.negative_control().id)
        .filter(|id| !observed_controls.contains(id))
        .cloned()
        .collect()
}

pub(super) fn require_exact_capability_inventory(
    metadata: &ScenarioMetadata,
    decisions: &[CapabilityDecisionEvidence],
) -> Result<(), ScenarioOutcomeEvidenceError> {
    let observed = decisions
        .iter()
        .map(|decision| decision.requirement().capability)
        .collect::<BTreeSet<_>>();
    let missing = metadata
        .capabilities
        .difference(&observed)
        .copied()
        .collect::<Vec<_>>();
    let unexpected = observed
        .difference(&metadata.capabilities)
        .copied()
        .collect::<Vec<_>>();
    if missing.is_empty() && unexpected.is_empty() {
        return Ok(());
    }
    Err(ScenarioOutcomeEvidenceError::InvalidCapabilityInventory {
        missing,
        unexpected,
    })
}

pub(super) fn adapter_contract_failures(
    metadata: &ScenarioMetadata,
    workspace_root: Option<&Path>,
    reports: &[InstalledAdapterReport],
) -> Result<Vec<ScenarioFailure>, ScenarioFailureConstructionError> {
    let mut failures = Vec::new();
    let observed = reports
        .iter()
        .map(InstalledAdapterReport::adapter)
        .collect::<BTreeSet<_>>();
    for adapter in metadata.adapters.difference(&observed) {
        failures.push(ScenarioFailure::adapter(
            *adapter,
            crate::ScenarioAdapterFailurePhase::Installation,
            "reviewed adapter was not installed",
        )?);
    }
    for adapter in observed.difference(&metadata.adapters) {
        failures.push(ScenarioFailure::adapter(
            *adapter,
            crate::ScenarioAdapterFailurePhase::Installation,
            "unreviewed adapter was installed",
        )?);
    }
    match workspace_root {
        Some(root) => {
            for report in reports {
                let shared_workspace = report.workspace_ownership().is_shared_scenario_workspace();
                let reported_scenario_root = report.filesystem_root() == root;
                let diagnostic = match (shared_workspace, reported_scenario_root) {
                    (true, false) => {
                        Some("installed adapter reported a different scenario workspace root")
                    }
                    (false, true) => Some(
                        "installed adapter claims an independent workspace but reported the scenario workspace root",
                    ),
                    (true, true) | (false, false) => None,
                };
                if let Some(diagnostic) = diagnostic {
                    failures.push(ScenarioFailure::adapter(
                        report.adapter(),
                        crate::ScenarioAdapterFailurePhase::Readback,
                        diagnostic,
                    )?);
                }
            }
        }
        None => {
            for adapter in &metadata.adapters {
                failures.push(ScenarioFailure::adapter(
                    *adapter,
                    crate::ScenarioAdapterFailurePhase::Installation,
                    "scenario adapter has no installed scenario workspace",
                )?);
            }
        }
    }

    let clock_matches = match metadata.clock {
        ClockControl::None => reports
            .iter()
            .all(|report| report.clock() == InstalledClockControl::None),
        ClockControl::Fixed(timestep) => {
            let Ok(seconds) = fixed_timestep_seconds(timestep) else {
                return Ok(vec![adapter_control_failure(
                    metadata,
                    reports,
                    crate::ScenarioAdapterFailurePhase::Installation,
                    "reviewed fixed timestep cannot be installed by the adapter",
                    "outcome.clock-control-without-adapter",
                    "reviewed fixed timestep has no declared or installed adapter",
                )?]);
            };
            let expected = InstalledClockControl::FixedSeconds {
                seconds_bits: seconds.to_bits(),
            };
            reports.iter().all(|report| {
                matches!(report.clock(), InstalledClockControl::None) || report.clock() == expected
            }) && reports.iter().any(|report| report.clock() == expected)
        }
        ClockControl::Wall => {
            reports.iter().all(|report| {
                matches!(
                    report.clock(),
                    InstalledClockControl::None | InstalledClockControl::Wall
                )
            }) && reports
                .iter()
                .any(|report| report.clock() == InstalledClockControl::Wall)
        }
    };
    let randomness_matches = match metadata.randomness {
        RandomnessControl::None => reports
            .iter()
            .all(|report| report.randomness() == InstalledRandomnessControl::None),
        RandomnessControl::Seed(seed) => {
            let expected = InstalledRandomnessControl::Seed(seed);
            reports.iter().all(|report| {
                matches!(report.randomness(), InstalledRandomnessControl::None)
                    || report.randomness() == expected
            }) && reports.iter().any(|report| report.randomness() == expected)
        }
    };
    if !clock_matches {
        failures.push(adapter_control_failure(
            metadata,
            reports,
            crate::ScenarioAdapterFailurePhase::Readback,
            "installed clock control differs from the reviewed scenario control",
            "outcome.clock-control-without-adapter",
            "reviewed clock control has no declared or installed adapter",
        )?);
    }
    if !randomness_matches {
        failures.push(adapter_control_failure(
            metadata,
            reports,
            crate::ScenarioAdapterFailurePhase::Readback,
            "installed randomness control differs from the reviewed scenario control",
            "outcome.randomness-control-without-adapter",
            "reviewed randomness control has no declared or installed adapter",
        )?);
    }
    Ok(failures)
}

fn adapter_control_failure(
    metadata: &ScenarioMetadata,
    reports: &[InstalledAdapterReport],
    phase: crate::ScenarioAdapterFailurePhase,
    adapter_diagnostic: &'static str,
    unbound_code: &'static str,
    unbound_diagnostic: &'static str,
) -> Result<ScenarioFailure, ScenarioFailureConstructionError> {
    let adapter = metadata
        .adapters
        .iter()
        .copied()
        .next()
        .or_else(|| reports.first().map(InstalledAdapterReport::adapter));
    match adapter {
        Some(adapter) => ScenarioFailure::adapter(adapter, phase, adapter_diagnostic),
        None => {
            let Ok(code) = HarnessContractCode::parse(unbound_code) else {
                return Err(ScenarioFailureConstructionError::EmptyDiagnostic);
            };
            ScenarioFailure::harness_contract(code, unbound_diagnostic)
        }
    }
}
