use std::collections::BTreeSet;

use acacia_validation::{EvidenceDigest, MutationOutcome, MutationSource, NegativeControlId};
use serde::{Deserialize, Serialize};

use crate::NegativeControlEvidence;

use super::{
    fixture::WireArtifact,
    observation::{WireValidatedObservation, validate_typed_observation_set},
    scenario::WireExecutionIdentity,
};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum WireMutationOutcome {
    Caught,
    Survived,
    Timeout,
    Unviable,
}

impl From<MutationOutcome> for WireMutationOutcome {
    fn from(value: MutationOutcome) -> Self {
        match value {
            MutationOutcome::Caught => Self::Caught,
            MutationOutcome::Survived => Self::Survived,
            MutationOutcome::Timeout => Self::Timeout,
            MutationOutcome::Unviable => Self::Unviable,
        }
    }
}

impl WireMutationOutcome {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Caught => "caught",
            Self::Survived => "survived",
            Self::Timeout => "timeout",
            Self::Unviable => "unviable",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub(super) enum WireMutationSource {
    CodeUnderTest {
        digest: EvidenceDigest,
    },
    ControlStimulus {
        control_id: NegativeControlId,
        digest: EvidenceDigest,
    },
}

impl WireMutationSource {
    fn from_source(value: &MutationSource) -> Self {
        match value {
            MutationSource::CodeUnderTest(digest) => Self::CodeUnderTest {
                digest: digest.clone(),
            },
            MutationSource::ControlStimulus(stimulus) => Self::ControlStimulus {
                control_id: stimulus.control_id().clone(),
                digest: stimulus.digest().clone(),
            },
        }
    }

    const fn kind(&self) -> &'static str {
        match self {
            Self::CodeUnderTest { .. } => "code-under-test",
            Self::ControlStimulus { .. } => "control-stimulus",
        }
    }

    fn control_id_field(&self) -> &str {
        match self {
            Self::CodeUnderTest { .. } => "",
            Self::ControlStimulus { control_id, .. } => control_id.as_str(),
        }
    }

    const fn digest(&self) -> &EvidenceDigest {
        match self {
            Self::CodeUnderTest { digest } | Self::ControlStimulus { digest, .. } => digest,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WireMutation {
    pub(super) digest: EvidenceDigest,
    pub(super) mutation_id: acacia_validation::MutationId,
    pub(super) source: WireMutationSource,
    pub(super) oracle_input_digest: EvidenceDigest,
    pub(super) outcome: WireMutationOutcome,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WireNegativeControlAttempt {
    pub(super) execution: WireExecutionIdentity,
    pub(super) authority_digest: EvidenceDigest,
    pub(super) control_id: NegativeControlId,
    pub(super) observations: Option<Vec<WireValidatedObservation>>,
    pub(super) artifacts: Vec<WireArtifact>,
    pub(super) attempt_digest: EvidenceDigest,
}

impl WireNegativeControlAttempt {
    fn validate(&self, policy_digest: &EvidenceDigest) -> Result<(), String> {
        self.execution.validate()?;
        if let Some(observations) = &self.observations {
            validate_typed_observation_set(observations, &self.artifacts)?;
            validate_observations(observations)?;
        }
        validate_artifacts(&self.artifacts)?;
        if self.expected_digest(policy_digest) != self.attempt_digest {
            return Err(
                "negative-control attempt digest does not match its exact evidence".to_owned(),
            );
        }
        Ok(())
    }

    fn expected_digest(&self, policy_digest: &EvidenceDigest) -> EvidenceDigest {
        let mut encoded = Vec::new();
        push_text(&mut encoded, "acacia-negative-control-attempt");
        push_text(&mut encoded, &self.execution.scenario_id);
        push_text(
            &mut encoded,
            self.execution.case_id.as_deref().unwrap_or_default(),
        );
        push_text(&mut encoded, self.authority_digest.as_str());
        push_text(&mut encoded, policy_digest.as_str());
        push_text(&mut encoded, self.control_id.as_str());
        match &self.observations {
            Some(observations) => {
                push_text(&mut encoded, "observed");
                push_count(&mut encoded, observations.len());
                for observation in observations {
                    push_text(&mut encoded, &observation.contract.observation_id);
                    push_text(&mut encoded, observation.contract.unit.as_str());
                    push_text(&mut encoded, observation.actual.kind().as_str());
                    push_text(&mut encoded, &observation.actual.canonical_text());
                    push_text(
                        &mut encoded,
                        match observation.verdict {
                            super::observation::WireObservationVerdict::Match => "match",
                            super::observation::WireObservationVerdict::Mismatch => "mismatch",
                        },
                    );
                }
            }
            None => push_text(&mut encoded, "not-observed"),
        }
        push_count(&mut encoded, self.artifacts.len());
        for artifact in &self.artifacts {
            push_text(&mut encoded, &artifact.artifact_id);
            push_text(&mut encoded, &artifact.logical_path);
            push_text(&mut encoded, &artifact.media_type);
            encoded.extend_from_slice(&artifact.content.byte_length.to_be_bytes());
            push_text(&mut encoded, artifact.content.digest.as_str());
        }
        EvidenceDigest::from_bytes(&encoded)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WireNegativeControl {
    pub(super) control_id: NegativeControlId,
    pub(super) mutation_id: acacia_validation::MutationId,
    pub(super) oracle_id: acacia_validation::OracleId,
    pub(super) observation_id: String,
    pub(super) mutation: WireMutation,
    pub(super) attempt: WireNegativeControlAttempt,
}

impl WireNegativeControl {
    pub(super) fn from_evidence(value: &NegativeControlEvidence) -> Self {
        let mutation = value.mutation();
        let attempt = value.attempt();
        Self {
            control_id: value.control_id().clone(),
            mutation_id: value.mutation_id().clone(),
            oracle_id: value.oracle_id().clone(),
            observation_id: value.observation_id().as_str().to_owned(),
            mutation: WireMutation {
                digest: mutation.digest().clone(),
                mutation_id: mutation.mutation_id().clone(),
                source: WireMutationSource::from_source(mutation.source()),
                oracle_input_digest: mutation.oracle_input_digest().clone(),
                outcome: mutation.outcome().into(),
            },
            attempt: WireNegativeControlAttempt {
                execution: WireExecutionIdentity::from_execution_id(attempt.execution_id()),
                authority_digest: attempt.authority_digest().clone(),
                control_id: attempt.control_id().clone(),
                observations: attempt.observations().map(|observations| {
                    observations
                        .observations()
                        .iter()
                        .map(WireValidatedObservation::from_typed)
                        .collect()
                }),
                artifacts: attempt
                    .artifacts()
                    .artifacts()
                    .map(WireArtifact::from_artifact)
                    .collect(),
                attempt_digest: attempt.digest().clone(),
            },
        }
    }

    pub(super) fn validate(
        &self,
        execution: &WireExecutionIdentity,
        authority_digest: &EvidenceDigest,
        policy_digest: &EvidenceDigest,
    ) -> Result<(), String> {
        crate::ObservationId::parse(&self.observation_id)
            .map_err(|error| format!("invalid negative-control observation ID: {error}"))?;
        if self.mutation_id != self.mutation.mutation_id {
            return Err("negative-control mutation IDs differ".to_owned());
        }
        if self.control_id != self.attempt.control_id {
            return Err("negative-control attempt control ID differs".to_owned());
        }
        if &self.attempt.execution != execution {
            return Err("negative-control attempt execution identity differs".to_owned());
        }
        if &self.attempt.authority_digest != authority_digest {
            return Err("negative-control attempt authority digest differs".to_owned());
        }
        if let WireMutationSource::ControlStimulus { control_id, .. } = &self.mutation.source {
            if control_id != &self.control_id {
                return Err("mutation stimulus control ID differs".to_owned());
            }
        } else {
            return Err("negative-control mutation does not use a control stimulus".to_owned());
        }
        self.attempt.validate(policy_digest)?;
        if self.mutation.oracle_input_digest != self.attempt.attempt_digest {
            return Err(
                "negative-control mutation does not bind its exact attempt digest".to_owned(),
            );
        }
        if self.mutation.expected_digest() != self.mutation.digest {
            return Err(
                "negative-control mutation digest does not match its exact fields".to_owned(),
            );
        }
        let bound_observation = self.attempt.observations.as_ref().and_then(|observations| {
            observations
                .iter()
                .find(|observation| observation.contract.observation_id == self.observation_id)
        });
        match self.mutation.outcome {
            WireMutationOutcome::Caught
                if bound_observation.is_none_or(|observation| {
                    observation.verdict != super::observation::WireObservationVerdict::Mismatch
                }) =>
            {
                return Err(
                    "caught negative control lacks its mismatching bound observation".to_owned(),
                );
            }
            WireMutationOutcome::Survived
                if bound_observation.is_none_or(|observation| {
                    observation.verdict != super::observation::WireObservationVerdict::Match
                }) =>
            {
                return Err(
                    "surviving negative control lacks its matching bound observation".to_owned(),
                );
            }
            WireMutationOutcome::Timeout | WireMutationOutcome::Unviable
                if bound_observation.is_some() =>
            {
                return Err(
                    "unobserved negative-control outcome carries a bound observation".to_owned(),
                );
            }
            WireMutationOutcome::Caught
            | WireMutationOutcome::Survived
            | WireMutationOutcome::Timeout
            | WireMutationOutcome::Unviable => {}
        }
        Ok(())
    }
}

fn validate_observations(observations: &[WireValidatedObservation]) -> Result<(), String> {
    for observation in observations {
        observation.validate_typed_verdict(observations)?;
    }
    Ok(())
}

impl WireMutation {
    fn expected_digest(&self) -> EvidenceDigest {
        canonical_digest(
            "acacia-validation-mutation-evidence",
            [
                self.mutation_id.as_str(),
                self.source.kind(),
                self.source.control_id_field(),
                self.source.digest().as_str(),
                self.oracle_input_digest.as_str(),
                self.outcome.as_str(),
            ],
        )
    }
}

fn canonical_digest<const N: usize>(domain: &str, fields: [&str; N]) -> EvidenceDigest {
    let mut encoded = Vec::new();
    push_text(&mut encoded, domain);
    for field in fields {
        push_text(&mut encoded, field);
    }
    EvidenceDigest::from_bytes(&encoded)
}

fn push_count(encoded: &mut Vec<u8>, count: usize) {
    encoded.extend_from_slice(&(count as u64).to_be_bytes());
}

fn push_text(encoded: &mut Vec<u8>, value: &str) {
    push_count(encoded, value.len());
    encoded.extend_from_slice(value.as_bytes());
}

fn validate_artifacts(artifacts: &[WireArtifact]) -> Result<(), String> {
    let mut previous = None;
    let mut logical_paths = BTreeSet::new();
    for artifact in artifacts {
        artifact.validate()?;
        if previous.is_some_and(|id: &str| id >= artifact.artifact_id.as_str()) {
            return Err("negative-control artifacts must be strictly ordered by ID".to_owned());
        }
        if !logical_paths.insert(artifact.logical_path.as_str()) {
            return Err("negative-control artifacts must have unique logical paths".to_owned());
        }
        previous = Some(artifact.artifact_id.as_str());
    }
    Ok(())
}
