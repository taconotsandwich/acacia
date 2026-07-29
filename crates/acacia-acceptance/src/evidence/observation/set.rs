use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use crate::evidence::artifact::ScenarioArtifactSet;

use super::{
    AuthorityBindingError, ObservationContract, ObservationId, ObservationRequirement,
    ObservationUnit, ObservationValue, ObservationValueKind,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ObservedObservation {
    id: ObservationId,
    unit: ObservationUnit,
    value: ObservationValue,
}

impl ObservedObservation {
    #[must_use]
    pub const fn new(id: ObservationId, unit: ObservationUnit, value: ObservationValue) -> Self {
        Self { id, unit, value }
    }

    #[must_use]
    pub const fn id(&self) -> &ObservationId {
        &self.id
    }

    #[must_use]
    pub const fn unit(&self) -> ObservationUnit {
        self.unit
    }

    #[must_use]
    pub const fn value(&self) -> &ObservationValue {
        &self.value
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObservationVerdict {
    Match,
    Mismatch,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TypedObservation {
    contract: ObservationContract,
    actual: ObservationValue,
    verdict: ObservationVerdict,
}

impl TypedObservation {
    fn evaluate(
        contract: ObservationContract,
        observed: ObservedObservation,
        reference: Option<&ObservedObservation>,
    ) -> Result<Self, ObservationEvaluationError> {
        if observed.unit != contract.unit() {
            return Err(ObservationEvaluationError::UnitMismatch {
                expected: contract.unit(),
                actual: observed.unit,
            });
        }
        let actual_kind = observed.value.kind();
        let expected_kind = contract.value_kind();
        if actual_kind != expected_kind {
            return Err(ObservationEvaluationError::ValueKindMismatch {
                expected: expected_kind,
                actual: actual_kind,
            });
        }
        let matches = if contract.referenced_observation_id().is_none() {
            contract.expectation().matches(&observed.value)
        } else {
            let reference_id = contract
                .referenced_observation_id()
                .expect("relational contracts retain a reference ID");
            let reference = reference.expect("relational reference presence was checked");
            if reference.unit != observed.unit {
                return Err(ObservationEvaluationError::RelationalUnitMismatch {
                    reference_id: reference_id.clone(),
                    observed: observed.unit,
                    reference: reference.unit,
                });
            }
            let reference_kind = reference.value.kind();
            if reference_kind != actual_kind {
                return Err(ObservationEvaluationError::RelationalValueKindMismatch {
                    reference_id: reference_id.clone(),
                    observed: actual_kind,
                    reference: reference_kind,
                });
            }
            observed.value == reference.value
        };
        let verdict = if matches {
            ObservationVerdict::Match
        } else {
            ObservationVerdict::Mismatch
        };
        Ok(Self {
            contract,
            actual: observed.value,
            verdict,
        })
    }

    #[must_use]
    pub const fn id(&self) -> &ObservationId {
        self.contract.id()
    }

    #[must_use]
    pub const fn contract(&self) -> &ObservationContract {
        &self.contract
    }

    #[must_use]
    pub const fn actual(&self) -> &ObservationValue {
        &self.actual
    }

    #[must_use]
    pub const fn verdict(&self) -> ObservationVerdict {
        self.verdict
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ObservationEvaluationError {
    UnitMismatch {
        expected: ObservationUnit,
        actual: ObservationUnit,
    },
    ValueKindMismatch {
        expected: ObservationValueKind,
        actual: ObservationValueKind,
    },
    RelationalUnitMismatch {
        reference_id: ObservationId,
        observed: ObservationUnit,
        reference: ObservationUnit,
    },
    RelationalValueKindMismatch {
        reference_id: ObservationId,
        observed: ObservationValueKind,
        reference: ObservationValueKind,
    },
}

impl fmt::Display for ObservationEvaluationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnitMismatch { expected, actual } => write!(
                formatter,
                "observed unit `{}` does not match contract unit `{}`",
                actual.as_str(),
                expected.as_str()
            ),
            Self::ValueKindMismatch { expected, actual } => write!(
                formatter,
                "observed {} value does not match contract {} value",
                actual.as_str(),
                expected.as_str()
            ),
            Self::RelationalUnitMismatch {
                reference_id,
                observed,
                reference,
            } => write!(
                formatter,
                "observation unit `{}` does not match referenced observation `{reference_id}` \
                 unit `{}`",
                observed.as_str(),
                reference.as_str()
            ),
            Self::RelationalValueKindMismatch {
                reference_id,
                observed,
                reference,
            } => write!(
                formatter,
                "observed {} value does not match referenced observation `{reference_id}` {} value",
                observed.as_str(),
                reference.as_str()
            ),
        }
    }
}

impl std::error::Error for ObservationEvaluationError {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ObservationSetContract {
    contracts: BTreeMap<ObservationId, ObservationContract>,
}

impl ObservationSetContract {
    pub fn new(contracts: Vec<ObservationContract>) -> Result<Self, ObservationSetError> {
        if contracts.is_empty() {
            return Err(ObservationSetError::EmptyContract);
        }
        let mut indexed = BTreeMap::new();
        let mut duplicate = BTreeSet::new();
        for contract in contracts {
            let id = contract.id().clone();
            if indexed.insert(id.clone(), contract).is_some() {
                duplicate.insert(id);
            }
        }
        if !duplicate.is_empty() {
            return Err(ObservationSetError::DuplicateContractIds(
                duplicate.into_iter().collect(),
            ));
        }
        let contract = Self { contracts: indexed };
        contract.validate_relational_contracts()?;
        Ok(contract)
    }

    #[must_use]
    pub fn contracts(&self) -> impl ExactSizeIterator<Item = &ObservationContract> {
        self.contracts.values()
    }

    #[must_use]
    pub fn contract(&self, id: &ObservationId) -> Option<&ObservationContract> {
        self.contracts.get(id)
    }

    pub fn finalize(
        &self,
        observations: Vec<ObservedObservation>,
        artifacts: &ScenarioArtifactSet,
    ) -> Result<TypedObservationSet, ObservationSetError> {
        self.finalize_with_inventory(observations, artifacts, true)
    }

    pub(crate) fn finalize_partial(
        &self,
        observations: Vec<ObservedObservation>,
        artifacts: &ScenarioArtifactSet,
    ) -> Result<TypedObservationSet, ObservationSetError> {
        self.finalize_with_inventory(observations, artifacts, false)
    }

    fn finalize_with_inventory(
        &self,
        observations: Vec<ObservedObservation>,
        artifacts: &ScenarioArtifactSet,
        require_complete: bool,
    ) -> Result<TypedObservationSet, ObservationSetError> {
        let declared = self.contracts.keys().cloned().collect::<BTreeSet<_>>();
        let required = self
            .contracts
            .values()
            .filter(|contract| contract.requirement() == ObservationRequirement::Required)
            .map(|contract| contract.id().clone())
            .collect::<BTreeSet<_>>();
        let mut counts = BTreeMap::<ObservationId, usize>::new();
        for observation in &observations {
            *counts.entry(observation.id.clone()).or_default() += 1;
        }
        let actual = counts.keys().cloned().collect::<BTreeSet<_>>();
        let missing = if require_complete {
            required.difference(&actual).cloned().collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let unexpected = actual.difference(&declared).cloned().collect::<Vec<_>>();
        let duplicate = counts
            .into_iter()
            .filter_map(|(id, count)| (count > 1).then_some(id))
            .collect::<Vec<_>>();
        if !missing.is_empty() || !unexpected.is_empty() || !duplicate.is_empty() {
            return Err(ObservationSetError::Inventory {
                missing,
                unexpected,
                duplicate,
            });
        }
        let observed_by_id = observations
            .into_iter()
            .map(|observation| (observation.id.clone(), observation))
            .collect::<BTreeMap<_, _>>();
        let mut typed = Vec::with_capacity(observed_by_id.len());
        for (id, contract) in &self.contracts {
            let Some(observed) = observed_by_id.get(id) else {
                continue;
            };
            if let Some(authority) = contract.authority() {
                authority.validate_binding(artifacts).map_err(|source| {
                    ObservationSetError::UnboundAuthority {
                        id: id.clone(),
                        source,
                    }
                })?;
            }
            let reference = contract
                .referenced_observation_id()
                .map(|reference_id| {
                    observed_by_id.get(reference_id).ok_or_else(|| {
                        ObservationSetError::RelationalObservationMissing {
                            observation_id: id.clone(),
                            reference_id: reference_id.clone(),
                        }
                    })
                })
                .transpose()?;
            typed.push(
                TypedObservation::evaluate(contract.clone(), observed.clone(), reference).map_err(
                    |source| ObservationSetError::InvalidObservation {
                        id: id.clone(),
                        source,
                    },
                )?,
            );
        }
        Ok(TypedObservationSet {
            observations: typed,
        })
    }

    fn validate_relational_contracts(&self) -> Result<(), ObservationSetError> {
        for (id, contract) in &self.contracts {
            if let Some(reference_id) = contract.referenced_observation_id() {
                let Some(reference) = self.contracts.get(reference_id) else {
                    return Err(ObservationSetError::RelationalContractMissing {
                        observation_id: id.clone(),
                        reference_id: reference_id.clone(),
                    });
                };
                if contract.unit() != reference.unit() {
                    return Err(ObservationSetError::RelationalContractUnitMismatch {
                        observation_id: id.clone(),
                        reference_id: reference_id.clone(),
                        observed: contract.unit(),
                        reference: reference.unit(),
                    });
                }
                if contract.value_kind() != reference.value_kind() {
                    return Err(ObservationSetError::RelationalContractValueKindMismatch {
                        observation_id: id.clone(),
                        reference_id: reference_id.clone(),
                        observed: contract.value_kind(),
                        reference: reference.value_kind(),
                    });
                }
                if contract.requirement() == ObservationRequirement::Required
                    && reference.requirement() == ObservationRequirement::Optional
                {
                    return Err(ObservationSetError::RelationalRequirementMismatch {
                        observation_id: id.clone(),
                        reference_id: reference_id.clone(),
                    });
                }
            }
        }
        let mut complete = BTreeSet::new();
        for start in self.contracts.keys() {
            if complete.contains(start) {
                continue;
            }
            let mut path = Vec::<ObservationId>::new();
            let mut positions = BTreeMap::new();
            let mut current = start;
            loop {
                if let Some(position) = positions.get(current).copied() {
                    let mut observation_ids = path[position..].to_vec();
                    let first = observation_ids
                        .iter()
                        .enumerate()
                        .min_by_key(|(_, id)| (*id).clone())
                        .map(|(index, _)| index)
                        .expect("relational cycle contains at least one observation");
                    observation_ids.rotate_left(first);
                    return Err(ObservationSetError::RelationalCycle { observation_ids });
                }
                if complete.contains(current) {
                    break;
                }
                positions.insert(current.clone(), path.len());
                path.push(current.clone());
                let Some(next) = self
                    .contracts
                    .get(current)
                    .and_then(ObservationContract::referenced_observation_id)
                else {
                    break;
                };
                current = next;
            }
            complete.extend(path);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TypedObservationSet {
    observations: Vec<TypedObservation>,
}

impl TypedObservationSet {
    #[must_use]
    pub fn observations(&self) -> &[TypedObservation] {
        &self.observations
    }

    #[must_use]
    pub fn observation(&self, id: &ObservationId) -> Option<&TypedObservation> {
        self.observations
            .binary_search_by(|observation| observation.id().cmp(id))
            .ok()
            .map(|index| &self.observations[index])
    }

    #[must_use]
    pub fn is_match(&self, id: &ObservationId) -> Option<bool> {
        self.observation(id)
            .map(|observation| observation.verdict == ObservationVerdict::Match)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ObservationSetError {
    EmptyContract,
    DuplicateContractIds(Vec<ObservationId>),
    Inventory {
        missing: Vec<ObservationId>,
        unexpected: Vec<ObservationId>,
        duplicate: Vec<ObservationId>,
    },
    InvalidObservation {
        id: ObservationId,
        source: ObservationEvaluationError,
    },
    UnboundAuthority {
        id: ObservationId,
        source: AuthorityBindingError,
    },
    RelationalContractMissing {
        observation_id: ObservationId,
        reference_id: ObservationId,
    },
    RelationalContractUnitMismatch {
        observation_id: ObservationId,
        reference_id: ObservationId,
        observed: ObservationUnit,
        reference: ObservationUnit,
    },
    RelationalContractValueKindMismatch {
        observation_id: ObservationId,
        reference_id: ObservationId,
        observed: ObservationValueKind,
        reference: ObservationValueKind,
    },
    RelationalRequirementMismatch {
        observation_id: ObservationId,
        reference_id: ObservationId,
    },
    RelationalObservationMissing {
        observation_id: ObservationId,
        reference_id: ObservationId,
    },
    RelationalCycle {
        observation_ids: Vec<ObservationId>,
    },
}

impl fmt::Display for ObservationSetError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyContract => {
                formatter.write_str("observation contract must require at least one observation")
            }
            Self::DuplicateContractIds(ids) => {
                write!(formatter, "observation contract repeats IDs {ids:?}")
            }
            Self::Inventory {
                missing,
                unexpected,
                duplicate,
            } => write!(
                formatter,
                "observation inventory mismatch; missing={missing:?}, \
                 unexpected={unexpected:?}, duplicate={duplicate:?}"
            ),
            Self::InvalidObservation { id, source } => {
                write!(
                    formatter,
                    "observation `{id}` violates its contract: {source}"
                )
            }
            Self::UnboundAuthority { id, source } => {
                write!(
                    formatter,
                    "observation `{id}` has unbound authority: {source}"
                )
            }
            Self::RelationalContractMissing {
                observation_id,
                reference_id,
            } => write!(
                formatter,
                "relational observation `{observation_id}` references undeclared observation \
                `{reference_id}`"
            ),
            Self::RelationalContractUnitMismatch {
                observation_id,
                reference_id,
                observed,
                reference,
            } => write!(
                formatter,
                "relational observation `{observation_id}` unit `{}` differs from referenced \
                 observation `{reference_id}` unit `{}`",
                observed.as_str(),
                reference.as_str()
            ),
            Self::RelationalContractValueKindMismatch {
                observation_id,
                reference_id,
                observed,
                reference,
            } => write!(
                formatter,
                "relational observation `{observation_id}` value kind `{}` differs from referenced \
                 observation `{reference_id}` value kind `{}`",
                observed.as_str(),
                reference.as_str()
            ),
            Self::RelationalRequirementMismatch {
                observation_id,
                reference_id,
            } => write!(
                formatter,
                "required relational observation `{observation_id}` cannot reference optional \
                 observation `{reference_id}`"
            ),
            Self::RelationalObservationMissing {
                observation_id,
                reference_id,
            } => write!(
                formatter,
                "relational observation `{observation_id}` was captured without referenced \
                 observation `{reference_id}`"
            ),
            Self::RelationalCycle { observation_ids } => write!(
                formatter,
                "relational observation contract contains cycle {observation_ids:?}"
            ),
        }
    }
}

impl std::error::Error for ObservationSetError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidObservation { source, .. } => Some(source),
            Self::UnboundAuthority { source, .. } => Some(source),
            Self::EmptyContract
            | Self::DuplicateContractIds(_)
            | Self::Inventory { .. }
            | Self::RelationalContractMissing { .. }
            | Self::RelationalContractUnitMismatch { .. }
            | Self::RelationalContractValueKindMismatch { .. }
            | Self::RelationalRequirementMismatch { .. }
            | Self::RelationalObservationMissing { .. }
            | Self::RelationalCycle { .. } => None,
        }
    }
}
