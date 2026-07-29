use std::collections::BTreeSet;

use acacia_validation::EvidenceDigest;
use serde::{Deserialize, Serialize};

use crate::{AuthorityBindingError, ObservationEvaluationError, ObservationSetError};

use super::super::observation::{WireObservationUnit, WireObservationValueKind};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
#[allow(clippy::enum_variant_names)]
pub(in crate::evidence::format::wire) enum WireObservationEvaluationProblem {
    UnitMismatch {
        expected: WireObservationUnit,
        actual: WireObservationUnit,
    },
    ValueKindMismatch {
        expected: WireObservationValueKind,
        actual: WireObservationValueKind,
    },
    RelationalUnitMismatch {
        reference_observation_id: String,
        observed: WireObservationUnit,
        reference: WireObservationUnit,
    },
    RelationalValueKindMismatch {
        reference_observation_id: String,
        observed: WireObservationValueKind,
        reference: WireObservationValueKind,
    },
}

impl WireObservationEvaluationProblem {
    fn from_error(value: &ObservationEvaluationError) -> Self {
        match value {
            ObservationEvaluationError::UnitMismatch { expected, actual } => Self::UnitMismatch {
                expected: (*expected).into(),
                actual: (*actual).into(),
            },
            ObservationEvaluationError::ValueKindMismatch { expected, actual } => {
                Self::ValueKindMismatch {
                    expected: (*expected).into(),
                    actual: (*actual).into(),
                }
            }
            ObservationEvaluationError::RelationalUnitMismatch {
                reference_id,
                observed,
                reference,
            } => Self::RelationalUnitMismatch {
                reference_observation_id: reference_id.as_str().to_owned(),
                observed: (*observed).into(),
                reference: (*reference).into(),
            },
            ObservationEvaluationError::RelationalValueKindMismatch {
                reference_id,
                observed,
                reference,
            } => Self::RelationalValueKindMismatch {
                reference_observation_id: reference_id.as_str().to_owned(),
                observed: (*observed).into(),
                reference: (*reference).into(),
            },
        }
    }

    fn validate(&self, observation_id: &str) -> Result<(), String> {
        match self {
            Self::UnitMismatch { expected, actual } if expected == actual => {
                Err("unit-mismatch problem records equal units".to_owned())
            }
            Self::ValueKindMismatch { expected, actual } if expected == actual => {
                Err("value-kind-mismatch problem records equal kinds".to_owned())
            }
            Self::RelationalUnitMismatch {
                reference_observation_id,
                observed,
                reference,
            } => {
                validate_id(reference_observation_id)?;
                if observation_id == reference_observation_id || observed == reference {
                    return Err("relational unit problem is self-contradictory".to_owned());
                }
                Ok(())
            }
            Self::RelationalValueKindMismatch {
                reference_observation_id,
                observed,
                reference,
            } => {
                validate_id(reference_observation_id)?;
                if observation_id == reference_observation_id || observed == reference {
                    return Err("relational value-kind problem is self-contradictory".to_owned());
                }
                Ok(())
            }
            Self::UnitMismatch { .. } | Self::ValueKindMismatch { .. } => Ok(()),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
#[allow(clippy::enum_variant_names)]
pub(in crate::evidence::format::wire) enum WireAuthorityBindingProblem {
    ArtifactMissing {
        artifact_id: String,
    },
    ArtifactDigestMismatch {
        artifact_id: String,
        expected: EvidenceDigest,
        actual: EvidenceDigest,
    },
}

impl WireAuthorityBindingProblem {
    fn from_error(value: &AuthorityBindingError) -> Self {
        match value {
            AuthorityBindingError::ArtifactMissing { artifact_id } => Self::ArtifactMissing {
                artifact_id: artifact_id.as_str().to_owned(),
            },
            AuthorityBindingError::ArtifactDigestMismatch {
                artifact_id,
                expected,
                actual,
            } => Self::ArtifactDigestMismatch {
                artifact_id: artifact_id.as_str().to_owned(),
                expected: expected.clone(),
                actual: actual.clone(),
            },
        }
    }

    fn validate(&self) -> Result<(), String> {
        let (artifact_id, unequal) = match self {
            Self::ArtifactMissing { artifact_id } => (artifact_id, true),
            Self::ArtifactDigestMismatch {
                artifact_id,
                expected,
                actual,
            } => (artifact_id, expected != actual),
        };
        crate::ScenarioArtifactId::parse(artifact_id)
            .map_err(|error| format!("invalid authority artifact ID: {error}"))?;
        if !unequal {
            return Err("artifact digest mismatch records equal digests".to_owned());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub(in crate::evidence::format::wire) enum WireObservationSetProblem {
    EmptyContract,
    DuplicateContractIds {
        observation_ids: Vec<String>,
    },
    Inventory {
        missing: Vec<String>,
        unexpected: Vec<String>,
        duplicate: Vec<String>,
    },
    InvalidObservation {
        observation_id: String,
        problem: WireObservationEvaluationProblem,
    },
    UnboundAuthority {
        observation_id: String,
        problem: WireAuthorityBindingProblem,
    },
    RelationalContractMissing {
        observation_id: String,
        reference_observation_id: String,
    },
    RelationalContractUnitMismatch {
        observation_id: String,
        reference_observation_id: String,
        observed: WireObservationUnit,
        reference: WireObservationUnit,
    },
    RelationalContractValueKindMismatch {
        observation_id: String,
        reference_observation_id: String,
        observed: WireObservationValueKind,
        reference: WireObservationValueKind,
    },
    RelationalRequirementMismatch {
        observation_id: String,
        reference_observation_id: String,
    },
    RelationalObservationMissing {
        observation_id: String,
        reference_observation_id: String,
    },
    RelationalCycle {
        observation_ids: Vec<String>,
    },
}

impl WireObservationSetProblem {
    pub(super) fn from_error(value: &ObservationSetError) -> Self {
        let ids = |values: &[crate::ObservationId]| {
            values
                .iter()
                .map(|value| value.as_str().to_owned())
                .collect()
        };
        match value {
            ObservationSetError::EmptyContract => Self::EmptyContract,
            ObservationSetError::DuplicateContractIds(values) => Self::DuplicateContractIds {
                observation_ids: ids(values),
            },
            ObservationSetError::Inventory {
                missing,
                unexpected,
                duplicate,
            } => Self::Inventory {
                missing: ids(missing),
                unexpected: ids(unexpected),
                duplicate: ids(duplicate),
            },
            ObservationSetError::InvalidObservation { id, source } => Self::InvalidObservation {
                observation_id: id.as_str().to_owned(),
                problem: WireObservationEvaluationProblem::from_error(source),
            },
            ObservationSetError::UnboundAuthority { id, source } => Self::UnboundAuthority {
                observation_id: id.as_str().to_owned(),
                problem: WireAuthorityBindingProblem::from_error(source),
            },
            ObservationSetError::RelationalContractMissing {
                observation_id,
                reference_id,
            } => Self::RelationalContractMissing {
                observation_id: observation_id.as_str().to_owned(),
                reference_observation_id: reference_id.as_str().to_owned(),
            },
            ObservationSetError::RelationalContractUnitMismatch {
                observation_id,
                reference_id,
                observed,
                reference,
            } => Self::RelationalContractUnitMismatch {
                observation_id: observation_id.as_str().to_owned(),
                reference_observation_id: reference_id.as_str().to_owned(),
                observed: (*observed).into(),
                reference: (*reference).into(),
            },
            ObservationSetError::RelationalContractValueKindMismatch {
                observation_id,
                reference_id,
                observed,
                reference,
            } => Self::RelationalContractValueKindMismatch {
                observation_id: observation_id.as_str().to_owned(),
                reference_observation_id: reference_id.as_str().to_owned(),
                observed: (*observed).into(),
                reference: (*reference).into(),
            },
            ObservationSetError::RelationalRequirementMismatch {
                observation_id,
                reference_id,
            } => Self::RelationalRequirementMismatch {
                observation_id: observation_id.as_str().to_owned(),
                reference_observation_id: reference_id.as_str().to_owned(),
            },
            ObservationSetError::RelationalObservationMissing {
                observation_id,
                reference_id,
            } => Self::RelationalObservationMissing {
                observation_id: observation_id.as_str().to_owned(),
                reference_observation_id: reference_id.as_str().to_owned(),
            },
            ObservationSetError::RelationalCycle { observation_ids } => Self::RelationalCycle {
                observation_ids: ids(observation_ids),
            },
        }
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        match self {
            Self::EmptyContract => Ok(()),
            Self::DuplicateContractIds { observation_ids } => {
                require_sorted_unique_nonempty(observation_ids, "duplicate contract IDs")
            }
            Self::Inventory {
                missing,
                unexpected,
                duplicate,
            } => {
                if missing.is_empty() && unexpected.is_empty() && duplicate.is_empty() {
                    return Err("observation inventory problem is empty".to_owned());
                }
                for (values, field) in [
                    (missing.as_slice(), "missing observations"),
                    (unexpected.as_slice(), "unexpected observations"),
                    (duplicate.as_slice(), "duplicate observations"),
                ] {
                    require_sorted_unique(values, field)?;
                }
                let missing = missing.iter().collect::<BTreeSet<_>>();
                if unexpected.iter().any(|id| missing.contains(id))
                    || duplicate.iter().any(|id| missing.contains(id))
                {
                    return Err("observation inventory categories contradict".to_owned());
                }
                Ok(())
            }
            Self::InvalidObservation {
                observation_id,
                problem,
            } => {
                validate_id(observation_id)?;
                problem.validate(observation_id)
            }
            Self::UnboundAuthority {
                observation_id,
                problem,
            } => {
                validate_id(observation_id)?;
                problem.validate()
            }
            Self::RelationalContractMissing {
                observation_id,
                reference_observation_id,
            }
            | Self::RelationalRequirementMismatch {
                observation_id,
                reference_observation_id,
            }
            | Self::RelationalObservationMissing {
                observation_id,
                reference_observation_id,
            } => validate_distinct_ids(observation_id, reference_observation_id),
            Self::RelationalContractUnitMismatch {
                observation_id,
                reference_observation_id,
                observed,
                reference,
            } => {
                validate_distinct_ids(observation_id, reference_observation_id)?;
                if observed == reference {
                    return Err("relational unit mismatch records equal units".to_owned());
                }
                Ok(())
            }
            Self::RelationalContractValueKindMismatch {
                observation_id,
                reference_observation_id,
                observed,
                reference,
            } => {
                validate_distinct_ids(observation_id, reference_observation_id)?;
                if observed == reference {
                    return Err("relational kind mismatch records equal kinds".to_owned());
                }
                Ok(())
            }
            Self::RelationalCycle { observation_ids } => {
                if observation_ids.len() < 2 {
                    return Err("relational cycle must contain at least two IDs".to_owned());
                }
                for id in observation_ids {
                    validate_id(id)?;
                }
                let unique = observation_ids.iter().collect::<BTreeSet<_>>();
                if unique.len() != observation_ids.len()
                    || observation_ids.first() != observation_ids.iter().min()
                {
                    return Err("relational cycle is not canonically rotated and unique".to_owned());
                }
                Ok(())
            }
        }
    }
}

fn validate_id(id: &str) -> Result<(), String> {
    crate::ObservationId::parse(id)
        .map(|_| ())
        .map_err(|error| format!("invalid observation failure ID: {error}"))
}

fn validate_distinct_ids(observation_id: &str, reference_id: &str) -> Result<(), String> {
    validate_id(observation_id)?;
    validate_id(reference_id)?;
    if observation_id == reference_id {
        Err("relational observation problem is self-referential".to_owned())
    } else {
        Ok(())
    }
}

fn require_sorted_unique(values: &[String], field: &str) -> Result<(), String> {
    for value in values {
        validate_id(value)?;
    }
    if values.windows(2).all(|pair| pair[0] < pair[1]) {
        Ok(())
    } else {
        Err(format!("{field} must be strictly ordered and unique"))
    }
}

fn require_sorted_unique_nonempty(values: &[String], field: &str) -> Result<(), String> {
    if values.is_empty() {
        return Err(format!("{field} must not be empty"));
    }
    require_sorted_unique(values, field)
}
