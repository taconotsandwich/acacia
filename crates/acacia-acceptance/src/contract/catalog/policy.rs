use std::{collections::BTreeSet, fmt};

use acacia_validation::{
    EvidenceDefinitionId, EvidenceDigest, MutationId, MutationSource, NegativeControl,
    NegativeControlId, OracleId,
};

use crate::evidence::{
    ExpectedValueAuthorityKind, ObservationContract, ObservationExpectation, ObservationId,
    ObservationRequirement, ObservationSetContract, ObservationValue,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ScenarioNegativeControlBinding {
    negative_control: NegativeControl,
    oracle_observation_id: ObservationId,
}

impl ScenarioNegativeControlBinding {
    #[must_use]
    #[cfg(test)]
    pub(crate) const fn new(
        negative_control: NegativeControl,
        oracle_observation_id: ObservationId,
    ) -> Self {
        Self {
            negative_control,
            oracle_observation_id,
        }
    }

    #[must_use]
    pub(crate) const fn negative_control(&self) -> &NegativeControl {
        &self.negative_control
    }

    #[must_use]
    pub(crate) const fn oracle_observation_id(&self) -> &ObservationId {
        &self.oracle_observation_id
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ScenarioEvidencePolicy {
    evidence_id: EvidenceDefinitionId,
    oracle_id: OracleId,
    oracle_observation_ids: BTreeSet<ObservationId>,
    observation_contract: ObservationSetContract,
    negative_control_bindings: Vec<ScenarioNegativeControlBinding>,
}

impl ScenarioEvidencePolicy {
    pub(crate) fn new(
        evidence_id: EvidenceDefinitionId,
        oracle_id: OracleId,
        oracle_observation_ids: Vec<ObservationId>,
        observation_contract: ObservationSetContract,
        mut negative_control_bindings: Vec<ScenarioNegativeControlBinding>,
    ) -> Result<Self, ScenarioEvidencePolicyError> {
        if oracle_observation_ids.is_empty() {
            return Err(ScenarioEvidencePolicyError::EmptyOracleObservationSet);
        }
        let mut oracle_observations = BTreeSet::new();
        let mut duplicate_observations = BTreeSet::new();
        for observation_id in oracle_observation_ids {
            if !oracle_observations.insert(observation_id.clone()) {
                duplicate_observations.insert(observation_id);
            }
        }
        if !duplicate_observations.is_empty() {
            return Err(ScenarioEvidencePolicyError::DuplicateOracleObservationIds(
                duplicate_observations.into_iter().collect(),
            ));
        }
        for observation_id in &oracle_observations {
            let Some(contract) = observation_contract.contract(observation_id) else {
                return Err(ScenarioEvidencePolicyError::UnknownOracleObservation {
                    observation_id: observation_id.clone(),
                });
            };
            if contract.requirement() != ObservationRequirement::Required {
                return Err(ScenarioEvidencePolicyError::OptionalOracleObservation {
                    observation_id: observation_id.clone(),
                });
            }
        }

        let mut control_ids = BTreeSet::new();
        let mut mutation_ids = BTreeSet::new();
        for binding in &negative_control_bindings {
            let control = binding.negative_control();
            if !control_ids.insert(control.id.clone()) {
                return Err(ScenarioEvidencePolicyError::DuplicateNegativeControlId {
                    control_id: control.id.clone(),
                });
            }
            if !mutation_ids.insert(control.mutation_id.clone()) {
                return Err(ScenarioEvidencePolicyError::DuplicateMutationId {
                    mutation_id: control.mutation_id.clone(),
                });
            }
            if control.oracle_id != oracle_id {
                return Err(ScenarioEvidencePolicyError::UnknownNegativeControlOracle {
                    control_id: control.id.clone(),
                    oracle_id: control.oracle_id.clone(),
                });
            }
            if !oracle_observations.contains(binding.oracle_observation_id()) {
                return Err(
                    ScenarioEvidencePolicyError::UnknownNegativeControlObservation {
                        control_id: control.id.clone(),
                        observation_id: binding.oracle_observation_id().clone(),
                    },
                );
            }
            if control.mutation.trim().is_empty() {
                return Err(ScenarioEvidencePolicyError::BlankNegativeControlField {
                    control_id: control.id.clone(),
                    field: "mutation",
                });
            }
            if control.expected_detection.trim().is_empty() {
                return Err(ScenarioEvidencePolicyError::BlankNegativeControlField {
                    control_id: control.id.clone(),
                    field: "expected detection",
                });
            }
        }
        negative_control_bindings
            .sort_by(|left, right| left.negative_control().id.cmp(&right.negative_control().id));
        Ok(Self {
            evidence_id,
            oracle_id,
            oracle_observation_ids: oracle_observations,
            observation_contract,
            negative_control_bindings,
        })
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
    pub(crate) const fn oracle_observation_ids(&self) -> &BTreeSet<ObservationId> {
        &self.oracle_observation_ids
    }

    #[must_use]
    pub(crate) const fn observation_contract(&self) -> &ObservationSetContract {
        &self.observation_contract
    }

    #[must_use]
    pub(crate) fn negative_control_bindings(&self) -> &[ScenarioNegativeControlBinding] {
        &self.negative_control_bindings
    }

    #[must_use]
    pub(crate) fn negative_control_binding(
        &self,
        control_id: &NegativeControlId,
    ) -> Option<&ScenarioNegativeControlBinding> {
        self.negative_control_bindings
            .binary_search_by(|binding| binding.negative_control().id.cmp(control_id))
            .ok()
            .map(|index| &self.negative_control_bindings[index])
    }

    #[must_use]
    pub(crate) fn negative_control_source(
        &self,
        control_id: &NegativeControlId,
    ) -> Option<MutationSource> {
        let binding = self.negative_control_binding(control_id)?;
        let control = binding.negative_control();
        let mut encoded = Vec::new();
        push_text(&mut encoded, "acacia-scenario-negative-control-stimulus");
        push_text(&mut encoded, self.digest().as_str());
        push_text(&mut encoded, control.id.as_str());
        push_text(&mut encoded, control.oracle_id.as_str());
        push_text(&mut encoded, binding.oracle_observation_id().as_str());
        push_text(&mut encoded, control.mutation_id.as_str());
        push_text(&mut encoded, &control.mutation);
        push_text(&mut encoded, &control.expected_detection);
        Some(MutationSource::control_stimulus(
            control.id.clone(),
            encoded,
        ))
    }

    #[must_use]
    pub(crate) fn digest(&self) -> EvidenceDigest {
        EvidenceDigest::from_bytes(&self.canonical_bytes())
    }

    fn canonical_bytes(&self) -> Vec<u8> {
        let mut encoded = Vec::new();
        push_text(&mut encoded, "acacia-scenario-evidence-policy");
        push_text(&mut encoded, self.evidence_id.as_str());
        push_text(&mut encoded, self.oracle_id.as_str());
        push_count(&mut encoded, self.oracle_observation_ids().len());
        for observation_id in self.oracle_observation_ids() {
            push_text(&mut encoded, observation_id.as_str());
        }
        push_count(&mut encoded, self.observation_contract().contracts().len());
        for contract in self.observation_contract().contracts() {
            push_contract(&mut encoded, contract);
        }
        push_count(&mut encoded, self.negative_control_bindings.len());
        for binding in &self.negative_control_bindings {
            let control = binding.negative_control();
            push_text(&mut encoded, control.id.as_str());
            push_text(&mut encoded, control.oracle_id.as_str());
            push_text(&mut encoded, binding.oracle_observation_id().as_str());
            push_text(&mut encoded, control.mutation_id.as_str());
            push_text(&mut encoded, &control.mutation);
            push_text(&mut encoded, &control.expected_detection);
        }
        encoded
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum ScenarioEvidencePolicyError {
    EmptyOracleObservationSet,
    DuplicateOracleObservationIds(Vec<ObservationId>),
    UnknownOracleObservation {
        observation_id: ObservationId,
    },
    OptionalOracleObservation {
        observation_id: ObservationId,
    },
    DuplicateNegativeControlId {
        control_id: NegativeControlId,
    },
    DuplicateMutationId {
        mutation_id: MutationId,
    },
    UnknownNegativeControlOracle {
        control_id: NegativeControlId,
        oracle_id: OracleId,
    },
    UnknownNegativeControlObservation {
        control_id: NegativeControlId,
        observation_id: ObservationId,
    },
    BlankNegativeControlField {
        control_id: NegativeControlId,
        field: &'static str,
    },
}

impl fmt::Display for ScenarioEvidencePolicyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyOracleObservationSet => {
                formatter.write_str("scenario evidence policy has no oracle observations")
            }
            Self::DuplicateOracleObservationIds(observation_ids) => write!(
                formatter,
                "scenario evidence policy repeats oracle observation IDs {observation_ids:?}"
            ),
            Self::UnknownOracleObservation { observation_id } => write!(
                formatter,
                "oracle observation `{observation_id}` is absent from the observation contract"
            ),
            Self::OptionalOracleObservation { observation_id } => write!(
                formatter,
                "oracle observation `{observation_id}` must be required"
            ),
            Self::DuplicateNegativeControlId { control_id } => write!(
                formatter,
                "scenario evidence policy repeats negative-control ID `{control_id}`"
            ),
            Self::DuplicateMutationId { mutation_id } => write!(
                formatter,
                "scenario evidence policy repeats mutation ID `{mutation_id}`"
            ),
            Self::UnknownNegativeControlOracle {
                control_id,
                oracle_id,
            } => write!(
                formatter,
                "negative control `{control_id}` references undeclared oracle `{oracle_id}`"
            ),
            Self::UnknownNegativeControlObservation {
                control_id,
                observation_id,
            } => write!(
                formatter,
                "negative control `{control_id}` references observation `{observation_id}` outside \
                 the exact oracle observation set"
            ),
            Self::BlankNegativeControlField { control_id, field } => write!(
                formatter,
                "negative control `{control_id}` has blank {field}"
            ),
        }
    }
}

impl std::error::Error for ScenarioEvidencePolicyError {}

fn push_contract(encoded: &mut Vec<u8>, contract: &ObservationContract) {
    push_text(encoded, contract.id().as_str());
    push_text(
        encoded,
        match contract.requirement() {
            ObservationRequirement::Required => "required",
            ObservationRequirement::Optional => "optional",
        },
    );
    push_text(encoded, contract.unit().as_str());
    push_text(encoded, contract.value_kind().as_str());
    match contract.expectation() {
        ObservationExpectation::Exact(expected) => {
            push_text(encoded, "exact");
            push_value(encoded, expected);
        }
        ObservationExpectation::WithinAbsolute {
            expected,
            tolerance,
        } => {
            push_text(encoded, "within-absolute");
            push_value(encoded, expected);
            push_value(encoded, tolerance);
        }
        ObservationExpectation::AtLeast(expected) => {
            push_text(encoded, "at-least");
            push_value(encoded, expected);
        }
        ObservationExpectation::AtMost(expected) => {
            push_text(encoded, "at-most");
            push_value(encoded, expected);
        }
        ObservationExpectation::BetweenInclusive { minimum, maximum } => {
            push_text(encoded, "between-inclusive");
            push_value(encoded, minimum);
            push_value(encoded, maximum);
        }
        ObservationExpectation::MatchesObservation(reference_id) => {
            push_text(encoded, "matches-observation");
            push_text(encoded, reference_id.as_str());
        }
    }
    let Some(authority) = contract.authority() else {
        push_text(encoded, "no-authority");
        return;
    };
    push_text(
        encoded,
        match authority.kind() {
            ExpectedValueAuthorityKind::ReviewedLiteral => "reviewed-literal",
            ExpectedValueAuthorityKind::FixtureArtifact => "fixture-artifact",
            ExpectedValueAuthorityKind::IndependentArtifact => "independent-artifact",
            ExpectedValueAuthorityKind::ExternalArtifact => "external-artifact",
            ExpectedValueAuthorityKind::HumanJudgmentArtifact => "human-judgment-artifact",
        },
    );
    push_text(
        encoded,
        authority
            .artifact_id()
            .map_or("", |artifact_id| artifact_id.as_str()),
    );
    push_text(
        encoded,
        authority
            .source_digest()
            .expect("every expected-value authority retains a digest")
            .as_str(),
    );
}

fn push_value(encoded: &mut Vec<u8>, value: &ObservationValue) {
    match value {
        ObservationValue::Bool(value) => {
            push_text(encoded, "bool");
            push_bytes(encoded, &[u8::from(*value)]);
        }
        ObservationValue::I64(value) => {
            push_text(encoded, "i64");
            push_bytes(encoded, &value.to_be_bytes());
        }
        ObservationValue::U64(value) => {
            push_text(encoded, "u64");
            push_bytes(encoded, &value.to_be_bytes());
        }
        ObservationValue::F32Bits(value) => {
            push_text(encoded, "f32-bits");
            push_bytes(encoded, &value.to_be_bytes());
        }
        ObservationValue::F64Bits(value) => {
            push_text(encoded, "f64-bits");
            push_bytes(encoded, &value.to_be_bytes());
        }
        ObservationValue::Text(value) => {
            push_text(encoded, "text");
            push_text(encoded, value);
        }
        ObservationValue::EvidenceDigest(value) => {
            push_text(encoded, "evidence-digest");
            push_text(encoded, value.as_str());
        }
    }
}

fn push_count(encoded: &mut Vec<u8>, count: usize) {
    encoded.extend_from_slice(&(count as u64).to_be_bytes());
}

fn push_text(encoded: &mut Vec<u8>, value: &str) {
    push_bytes(encoded, value.as_bytes());
}

fn push_bytes(encoded: &mut Vec<u8>, value: &[u8]) {
    encoded.extend_from_slice(&(value.len() as u64).to_be_bytes());
    encoded.extend_from_slice(value);
}
