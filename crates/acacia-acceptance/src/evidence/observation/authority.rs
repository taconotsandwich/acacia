use std::fmt;

use acacia_validation::EvidenceDigest;

use crate::evidence::artifact::{ScenarioArtifactId, ScenarioArtifactSet};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExpectedValueAuthorityKind {
    ReviewedLiteral,
    FixtureArtifact,
    IndependentArtifact,
    ExternalArtifact,
    HumanJudgmentArtifact,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum ExpectedValueAuthorityBinding {
    ReviewedLiteral {
        source_digest: EvidenceDigest,
    },
    FixtureArtifact {
        artifact_id: ScenarioArtifactId,
        digest: EvidenceDigest,
    },
    IndependentArtifact {
        artifact_id: ScenarioArtifactId,
        digest: EvidenceDigest,
    },
    ExternalArtifact {
        artifact_id: ScenarioArtifactId,
        digest: EvidenceDigest,
    },
    HumanJudgmentArtifact {
        artifact_id: ScenarioArtifactId,
        digest: EvidenceDigest,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpectedValueAuthority {
    binding: ExpectedValueAuthorityBinding,
}

impl ExpectedValueAuthority {
    #[must_use]
    pub const fn reviewed_literal(source_digest: EvidenceDigest) -> Self {
        Self {
            binding: ExpectedValueAuthorityBinding::ReviewedLiteral { source_digest },
        }
    }

    #[must_use]
    pub const fn fixture_artifact(artifact_id: ScenarioArtifactId, digest: EvidenceDigest) -> Self {
        Self {
            binding: ExpectedValueAuthorityBinding::FixtureArtifact {
                artifact_id,
                digest,
            },
        }
    }

    #[must_use]
    pub const fn independent_artifact(
        artifact_id: ScenarioArtifactId,
        digest: EvidenceDigest,
    ) -> Self {
        Self {
            binding: ExpectedValueAuthorityBinding::IndependentArtifact {
                artifact_id,
                digest,
            },
        }
    }

    #[must_use]
    pub const fn external_artifact(
        artifact_id: ScenarioArtifactId,
        digest: EvidenceDigest,
    ) -> Self {
        Self {
            binding: ExpectedValueAuthorityBinding::ExternalArtifact {
                artifact_id,
                digest,
            },
        }
    }

    #[must_use]
    pub const fn human_judgment_artifact(
        artifact_id: ScenarioArtifactId,
        digest: EvidenceDigest,
    ) -> Self {
        Self {
            binding: ExpectedValueAuthorityBinding::HumanJudgmentArtifact {
                artifact_id,
                digest,
            },
        }
    }

    #[must_use]
    pub const fn kind(&self) -> ExpectedValueAuthorityKind {
        match &self.binding {
            ExpectedValueAuthorityBinding::ReviewedLiteral { .. } => {
                ExpectedValueAuthorityKind::ReviewedLiteral
            }
            ExpectedValueAuthorityBinding::FixtureArtifact { .. } => {
                ExpectedValueAuthorityKind::FixtureArtifact
            }
            ExpectedValueAuthorityBinding::IndependentArtifact { .. } => {
                ExpectedValueAuthorityKind::IndependentArtifact
            }
            ExpectedValueAuthorityBinding::ExternalArtifact { .. } => {
                ExpectedValueAuthorityKind::ExternalArtifact
            }
            ExpectedValueAuthorityBinding::HumanJudgmentArtifact { .. } => {
                ExpectedValueAuthorityKind::HumanJudgmentArtifact
            }
        }
    }

    #[must_use]
    pub const fn source_digest(&self) -> Option<&EvidenceDigest> {
        match &self.binding {
            ExpectedValueAuthorityBinding::ReviewedLiteral { source_digest } => Some(source_digest),
            ExpectedValueAuthorityBinding::FixtureArtifact { digest, .. }
            | ExpectedValueAuthorityBinding::IndependentArtifact { digest, .. }
            | ExpectedValueAuthorityBinding::ExternalArtifact { digest, .. }
            | ExpectedValueAuthorityBinding::HumanJudgmentArtifact { digest, .. } => Some(digest),
        }
    }

    #[must_use]
    pub const fn artifact_id(&self) -> Option<&ScenarioArtifactId> {
        match &self.binding {
            ExpectedValueAuthorityBinding::FixtureArtifact { artifact_id, .. }
            | ExpectedValueAuthorityBinding::IndependentArtifact { artifact_id, .. }
            | ExpectedValueAuthorityBinding::ExternalArtifact { artifact_id, .. }
            | ExpectedValueAuthorityBinding::HumanJudgmentArtifact { artifact_id, .. } => {
                Some(artifact_id)
            }
            ExpectedValueAuthorityBinding::ReviewedLiteral { .. } => None,
        }
    }

    pub(super) fn validate_binding(
        &self,
        artifacts: &ScenarioArtifactSet,
    ) -> Result<(), AuthorityBindingError> {
        match &self.binding {
            ExpectedValueAuthorityBinding::ReviewedLiteral { .. } => Ok(()),
            ExpectedValueAuthorityBinding::FixtureArtifact {
                artifact_id,
                digest,
            }
            | ExpectedValueAuthorityBinding::IndependentArtifact {
                artifact_id,
                digest,
            }
            | ExpectedValueAuthorityBinding::ExternalArtifact {
                artifact_id,
                digest,
            }
            | ExpectedValueAuthorityBinding::HumanJudgmentArtifact {
                artifact_id,
                digest,
            } => {
                let artifact = artifacts.get(artifact_id).ok_or_else(|| {
                    AuthorityBindingError::ArtifactMissing {
                        artifact_id: artifact_id.clone(),
                    }
                })?;
                if artifact.digest() != digest {
                    return Err(AuthorityBindingError::ArtifactDigestMismatch {
                        artifact_id: artifact_id.clone(),
                        expected: digest.clone(),
                        actual: artifact.digest().clone(),
                    });
                }
                Ok(())
            }
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AuthorityBindingError {
    ArtifactMissing {
        artifact_id: ScenarioArtifactId,
    },
    ArtifactDigestMismatch {
        artifact_id: ScenarioArtifactId,
        expected: EvidenceDigest,
        actual: EvidenceDigest,
    },
}

impl fmt::Display for AuthorityBindingError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ArtifactMissing { artifact_id } => {
                write!(formatter, "artifact `{artifact_id}` was not captured")
            }
            Self::ArtifactDigestMismatch {
                artifact_id,
                expected,
                actual,
            } => write!(
                formatter,
                "artifact `{artifact_id}` digest mismatch; expected `{expected}`, actual `{actual}`"
            ),
        }
    }
}

impl std::error::Error for AuthorityBindingError {}
