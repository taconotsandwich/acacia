use std::collections::BTreeSet;

use acacia_validation::EvidenceDigest;

use crate::{FixtureIdentity, FixtureSourceKind, ScenarioTeardownFailure};

use super::{ObservationSetError, ScenarioFailureConstructionError};
use crate::evidence::observation::{AuthorityBindingError, ObservationEvaluationError};

pub(super) fn validate_observation_set_error(
    error: &ObservationSetError,
) -> Result<(), ScenarioFailureConstructionError> {
    match error {
        ObservationSetError::Inventory {
            missing,
            unexpected,
            duplicate,
        } => {
            if missing.is_empty() && unexpected.is_empty() && duplicate.is_empty() {
                return Err(ScenarioFailureConstructionError::EmptyObservationInventory);
            }
            if !strictly_sorted_unique(missing)
                || !strictly_sorted_unique(unexpected)
                || !strictly_sorted_unique(duplicate)
            {
                return Err(ScenarioFailureConstructionError::NonCanonicalObservationInventory);
            }
            let missing = missing.iter().collect::<BTreeSet<_>>();
            if unexpected.iter().any(|id| missing.contains(id))
                || duplicate.iter().any(|id| missing.contains(id))
            {
                return Err(ScenarioFailureConstructionError::NonCanonicalObservationInventory);
            }
        }
        ObservationSetError::DuplicateContractIds(ids) => {
            if ids.is_empty() || !strictly_sorted_unique(ids) {
                return Err(ScenarioFailureConstructionError::NonCanonicalObservationInventory);
            }
        }
        ObservationSetError::InvalidObservation { id, source } => {
            let genuine = match source {
                ObservationEvaluationError::UnitMismatch { expected, actual } => expected != actual,
                ObservationEvaluationError::ValueKindMismatch { expected, actual } => {
                    expected != actual
                }
                ObservationEvaluationError::RelationalUnitMismatch {
                    reference_id,
                    observed,
                    reference,
                } => id != reference_id && observed != reference,
                ObservationEvaluationError::RelationalValueKindMismatch {
                    reference_id,
                    observed,
                    reference,
                } => id != reference_id && observed != reference,
            };
            if !genuine {
                return Err(ScenarioFailureConstructionError::ContradictoryObservationSetError);
            }
        }
        ObservationSetError::UnboundAuthority { source, .. } => {
            if let AuthorityBindingError::ArtifactDigestMismatch {
                expected, actual, ..
            } = source
            {
                if expected == actual {
                    return Err(ScenarioFailureConstructionError::ContradictoryObservationSetError);
                }
            }
        }
        ObservationSetError::RelationalContractMissing {
            observation_id,
            reference_id,
        }
        | ObservationSetError::RelationalRequirementMismatch {
            observation_id,
            reference_id,
        }
        | ObservationSetError::RelationalObservationMissing {
            observation_id,
            reference_id,
        } => {
            if observation_id == reference_id {
                return Err(ScenarioFailureConstructionError::ContradictoryObservationSetError);
            }
        }
        ObservationSetError::RelationalContractUnitMismatch {
            observation_id,
            reference_id,
            observed,
            reference,
        } => {
            if observation_id == reference_id || observed == reference {
                return Err(ScenarioFailureConstructionError::ContradictoryObservationSetError);
            }
        }
        ObservationSetError::RelationalContractValueKindMismatch {
            observation_id,
            reference_id,
            observed,
            reference,
        } => {
            if observation_id == reference_id || observed == reference {
                return Err(ScenarioFailureConstructionError::ContradictoryObservationSetError);
            }
        }
        ObservationSetError::RelationalCycle { observation_ids } => {
            if observation_ids.len() < 2
                || observation_ids.iter().collect::<BTreeSet<_>>().len() != observation_ids.len()
                || observation_ids.first() != observation_ids.iter().min()
            {
                return Err(ScenarioFailureConstructionError::InvalidRelationalCycle);
            }
        }
        ObservationSetError::EmptyContract => {}
    }
    Ok(())
}

pub(super) fn validate_process_name(
    process_name: impl Into<String>,
) -> Result<String, ScenarioFailureConstructionError> {
    let process_name = process_name.into();
    if process_name.trim().is_empty() {
        Err(ScenarioFailureConstructionError::EmptyProcessName)
    } else {
        Ok(process_name)
    }
}

pub(super) fn validate_diagnostic(
    diagnostic: impl Into<String>,
) -> Result<String, ScenarioFailureConstructionError> {
    let diagnostic = diagnostic.into();
    if diagnostic.trim().is_empty() {
        Err(ScenarioFailureConstructionError::EmptyDiagnostic)
    } else {
        Ok(diagnostic)
    }
}

pub(super) fn validate_step_text(
    text: impl Into<String>,
) -> Result<String, ScenarioFailureConstructionError> {
    let text = text.into();
    if text.trim().is_empty() {
        Err(ScenarioFailureConstructionError::EmptyStepText)
    } else {
        Ok(text)
    }
}

pub(super) fn validate_fixture_binding(
    expected: &FixtureIdentity,
    observed_source_kind: FixtureSourceKind,
    observed_name: &str,
    observed_digest: Option<&EvidenceDigest>,
) -> Result<(), ScenarioFailureConstructionError> {
    if expected.name.trim().is_empty() || observed_name.trim().is_empty() {
        return Err(ScenarioFailureConstructionError::EmptyFixtureName);
    }
    if expected.source_kind == observed_source_kind
        && expected.name == observed_name
        && observed_digest == Some(&expected.content_digest)
    {
        return Err(ScenarioFailureConstructionError::MatchingFixtureBinding);
    }
    Ok(())
}

pub(super) fn validate_teardown_failure(
    failure: &ScenarioTeardownFailure,
) -> Result<(), ScenarioFailureConstructionError> {
    if failure.resource.trim().is_empty() || failure.message.trim().is_empty() {
        Err(ScenarioFailureConstructionError::EmptyTeardownFailure)
    } else {
        Ok(())
    }
}

fn strictly_sorted_unique<T: Ord>(values: &[T]) -> bool {
    values.windows(2).all(|pair| pair[0] < pair[1])
}
