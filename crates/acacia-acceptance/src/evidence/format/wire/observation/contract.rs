use acacia_validation::EvidenceDigest;
use serde::{Deserialize, Serialize};

use crate::{ExpectedValueAuthority, ExpectedValueAuthorityKind, ObservationContract};

use super::{
    WireObservationExpectation, WireObservationRequirement, WireObservationUnit,
    WireObservationValueKind,
};
use crate::evidence::format::wire::fixture::WireArtifact;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub(in crate::evidence::format::wire) enum WireExpectedValueAuthority {
    ReviewedLiteral {
        source_digest: EvidenceDigest,
    },
    FixtureArtifact {
        artifact_id: String,
        digest: EvidenceDigest,
    },
    IndependentArtifact {
        artifact_id: String,
        digest: EvidenceDigest,
    },
    ExternalArtifact {
        artifact_id: String,
        digest: EvidenceDigest,
    },
    HumanJudgmentArtifact {
        artifact_id: String,
        digest: EvidenceDigest,
    },
}

impl WireExpectedValueAuthority {
    fn from_authority(value: &ExpectedValueAuthority) -> Self {
        let digest = value
            .source_digest()
            .expect("every expected-value authority carries a digest")
            .clone();
        let artifact = || {
            value
                .artifact_id()
                .expect("artifact authority carries an artifact ID")
                .as_str()
                .to_owned()
        };
        match value.kind() {
            ExpectedValueAuthorityKind::ReviewedLiteral => Self::ReviewedLiteral {
                source_digest: digest,
            },
            ExpectedValueAuthorityKind::FixtureArtifact => Self::FixtureArtifact {
                artifact_id: artifact(),
                digest,
            },
            ExpectedValueAuthorityKind::IndependentArtifact => Self::IndependentArtifact {
                artifact_id: artifact(),
                digest,
            },
            ExpectedValueAuthorityKind::ExternalArtifact => Self::ExternalArtifact {
                artifact_id: artifact(),
                digest,
            },
            ExpectedValueAuthorityKind::HumanJudgmentArtifact => Self::HumanJudgmentArtifact {
                artifact_id: artifact(),
                digest,
            },
        }
    }

    fn validate(&self) -> Result<(), String> {
        let artifact_id = match self {
            Self::ReviewedLiteral { .. } => None,
            Self::FixtureArtifact { artifact_id, .. }
            | Self::IndependentArtifact { artifact_id, .. }
            | Self::ExternalArtifact { artifact_id, .. }
            | Self::HumanJudgmentArtifact { artifact_id, .. } => Some(artifact_id),
        };
        if let Some(artifact_id) = artifact_id {
            crate::ScenarioArtifactId::parse(artifact_id)
                .map_err(|error| format!("invalid authority artifact ID: {error}"))?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::evidence::format::wire) struct WireObservationContract {
    pub(in crate::evidence::format::wire) observation_id: String,
    pub(in crate::evidence::format::wire) requirement: WireObservationRequirement,
    pub(in crate::evidence::format::wire) unit: WireObservationUnit,
    pub(in crate::evidence::format::wire) value_kind: WireObservationValueKind,
    pub(in crate::evidence::format::wire) expectation: WireObservationExpectation,
    pub(in crate::evidence::format::wire) authority: Option<WireExpectedValueAuthority>,
}

impl WireObservationContract {
    pub(super) fn from_contract(value: &ObservationContract) -> Self {
        Self {
            observation_id: value.id().as_str().to_owned(),
            requirement: value.requirement().into(),
            unit: value.unit().into(),
            value_kind: value.value_kind().into(),
            expectation: WireObservationExpectation::from_expectation(value.expectation()),
            authority: value
                .authority()
                .map(WireExpectedValueAuthority::from_authority),
        }
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        crate::ObservationId::parse(&self.observation_id)
            .map_err(|error| format!("invalid observation contract ID: {error}"))?;
        self.expectation.validate(self.value_kind)?;
        if self.unit != WireObservationUnit::Unitless
            && !matches!(
                self.value_kind,
                WireObservationValueKind::I64
                    | WireObservationValueKind::U64
                    | WireObservationValueKind::F32Bits
                    | WireObservationValueKind::F64Bits
            )
        {
            return Err("non-unitless observation must contain a numeric value".to_owned());
        }
        let relational = matches!(
            self.expectation,
            WireObservationExpectation::MatchesObservation { .. }
        );
        if relational == self.authority.is_some() {
            return Err(
                "relational contracts omit authority and literal contracts require it".to_owned(),
            );
        }
        if let WireObservationExpectation::MatchesObservation {
            reference_observation_id,
        } = &self.expectation
        {
            if reference_observation_id == &self.observation_id {
                return Err("observation contract is self-referential".to_owned());
            }
        }
        if let Some(authority) = &self.authority {
            authority.validate()?;
        }
        Ok(())
    }

    pub(super) fn validate_authority_binding(
        &self,
        artifacts: &[WireArtifact],
    ) -> Result<(), String> {
        let Some(authority) = &self.authority else {
            return Ok(());
        };
        let (artifact_id, digest) = match authority {
            WireExpectedValueAuthority::ReviewedLiteral { .. } => return Ok(()),
            WireExpectedValueAuthority::FixtureArtifact {
                artifact_id,
                digest,
            }
            | WireExpectedValueAuthority::IndependentArtifact {
                artifact_id,
                digest,
            }
            | WireExpectedValueAuthority::ExternalArtifact {
                artifact_id,
                digest,
            }
            | WireExpectedValueAuthority::HumanJudgmentArtifact {
                artifact_id,
                digest,
            } => (artifact_id, digest),
        };
        let matches = artifacts
            .iter()
            .filter(|artifact| artifact.artifact_id == *artifact_id)
            .collect::<Vec<_>>();
        let [artifact] = matches.as_slice() else {
            return Err(format!(
                "observation authority artifact `{artifact_id}` is not captured exactly once"
            ));
        };
        if artifact.content.digest != *digest {
            return Err(format!(
                "observation authority artifact `{artifact_id}` has a different digest"
            ));
        }
        Ok(())
    }
}
