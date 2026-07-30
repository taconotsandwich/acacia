use crate::CapabilityPreflightStatus;

use super::{
    WireCapabilityDecision, WireFixture, WireMutationOutcome, WireNegativeControl,
    WireObservationVerdict, WireScenarioBody, WireScenarioFailure, WireTeardown,
    WireValidatedObservation,
};

pub(super) fn validate(value: &WireScenarioBody) -> Result<(), String> {
    let execution = &value.execution;
    validate_observation_failures(&execution.validated_observations, &execution.failures)?;
    validate_negative_control_failures(&execution.negative_controls, &execution.failures)?;
    validate_capability_failures(&execution.capability_decisions, &execution.failures)?;
    validate_teardown_failures(&execution.teardown, &execution.failures)?;
    validate_fixture_failures(value.fixture.as_ref(), &execution.failures)
}

pub(super) fn validate_observation_failures(
    observations: &[WireValidatedObservation],
    failures: &[WireScenarioFailure],
) -> Result<(), String> {
    for observation in observations
        .iter()
        .filter(|observation| observation.verdict == WireObservationVerdict::Mismatch)
    {
        let count = failures
            .iter()
            .filter(|failure| {
                matches!(
                    failure,
                    WireScenarioFailure::ObservationMismatch {
                        observation: failed
                    } if failed == observation
                )
            })
            .count();
        if count != 1 {
            return Err("mismatching observation lacks exactly one equal failure".to_owned());
        }
    }
    for failure in failures {
        let WireScenarioFailure::ObservationMismatch { observation } = failure else {
            continue;
        };
        let count = observations
            .iter()
            .filter(|candidate| {
                candidate.verdict == WireObservationVerdict::Mismatch && *candidate == observation
            })
            .count();
        if count != 1 {
            return Err(
                "observation-mismatch failure lacks exactly one equal observation".to_owned(),
            );
        }
    }
    Ok(())
}

fn validate_negative_control_failures(
    controls: &[WireNegativeControl],
    failures: &[WireScenarioFailure],
) -> Result<(), String> {
    for control in controls
        .iter()
        .filter(|control| control.mutation.outcome != WireMutationOutcome::Caught)
    {
        let count = failures
            .iter()
            .filter(|failure| {
                matches!(
                    failure,
                    WireScenarioFailure::NegativeControl {
                        control_id,
                        mutation_id,
                        outcome,
                    } if control_id == &control.control_id
                        && mutation_id == &control.mutation_id
                        && *outcome == control.mutation.outcome
                )
            })
            .count();
        if count != 1 {
            return Err("uncaught negative control lacks exactly one equal failure".to_owned());
        }
    }
    for failure in failures {
        let WireScenarioFailure::NegativeControl {
            control_id,
            mutation_id,
            outcome,
        } = failure
        else {
            continue;
        };
        let count = controls
            .iter()
            .filter(|control| {
                control.mutation.outcome != WireMutationOutcome::Caught
                    && &control.control_id == control_id
                    && &control.mutation_id == mutation_id
                    && control.mutation.outcome == *outcome
            })
            .count();
        if count != 1 {
            return Err("negative-control failure lacks exactly one equal control".to_owned());
        }
    }
    Ok(())
}

pub(super) fn validate_capability_failures(
    decisions: &[WireCapabilityDecision],
    failures: &[WireScenarioFailure],
) -> Result<(), String> {
    for failure in failures {
        let WireScenarioFailure::Capability { decision } = failure else {
            continue;
        };
        let count = decisions
            .iter()
            .filter(|candidate| {
                candidate.status() != CapabilityPreflightStatus::Available && *candidate == decision
            })
            .count();
        if count != 1 {
            return Err(
                "capability failure lacks exactly one equal non-available decision".to_owned(),
            );
        }
    }
    Ok(())
}

pub(super) fn validate_teardown_failures(
    teardown: &WireTeardown,
    failures: &[WireScenarioFailure],
) -> Result<(), String> {
    if let WireTeardown::Completed { phases } = teardown {
        for phase in phases {
            for teardown_failure in &phase.failures {
                let count = failures
                    .iter()
                    .filter(|failure| {
                        matches!(
                            failure,
                            WireScenarioFailure::Teardown {
                                phase: failed_phase,
                                resource,
                                message,
                            } if failed_phase == &phase.phase
                                && resource == &teardown_failure.resource
                                && message == &teardown_failure.message
                        )
                    })
                    .count();
                if count != 1 {
                    return Err(
                        "teardown phase failure lacks exactly one equal scenario failure"
                            .to_owned(),
                    );
                }
            }
        }
    }
    for failure in failures {
        let WireScenarioFailure::Teardown {
            phase,
            resource,
            message,
        } = failure
        else {
            continue;
        };
        let count = match teardown {
            WireTeardown::Completed { phases } => phases
                .iter()
                .filter(|candidate| candidate.phase == *phase)
                .flat_map(|candidate| &candidate.failures)
                .filter(|candidate| {
                    candidate.resource == *resource && candidate.message == *message
                })
                .count(),
            WireTeardown::NotStarted { .. } => 0,
        };
        if count != 1 {
            return Err(
                "teardown scenario failure lacks exactly one equal phase failure".to_owned(),
            );
        }
    }
    Ok(())
}

pub(super) fn validate_fixture_failures(
    fixture: Option<&WireFixture>,
    failures: &[WireScenarioFailure],
) -> Result<(), String> {
    for failure in failures {
        if let WireScenarioFailure::FixtureBinding { expected, .. } = failure {
            if fixture != Some(expected) {
                return Err(
                    "fixture-binding failure expects a missing or different scenario fixture"
                        .to_owned(),
                );
            }
        }
    }
    Ok(())
}
