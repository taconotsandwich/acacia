use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{
    EvidenceDigest, EvidenceValidationError, GitCommit,
    evidence::{EvidenceMapping, RunIdentity},
    evidence_validation::validate_bundle,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvidenceBundle {
    pub(crate) run: RunIdentity,
    pub(crate) mappings: Vec<EvidenceMapping>,
}

#[derive(Debug)]
pub enum EvidenceBundleParseError {
    Json(serde_json::Error),
    Validation(EvidenceValidationError),
    Noncanonical,
}

impl fmt::Display for EvidenceBundleParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(error) => write!(formatter, "invalid evidence bundle JSON: {error}"),
            Self::Validation(error) => error.fmt(formatter),
            Self::Noncanonical => {
                formatter.write_str("evidence bundle JSON is not canonically encoded")
            }
        }
    }
}

impl std::error::Error for EvidenceBundleParseError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(error) => Some(error),
            Self::Validation(error) => Some(error),
            Self::Noncanonical => None,
        }
    }
}

impl EvidenceBundle {
    pub fn new(
        run: RunIdentity,
        mut mappings: Vec<EvidenceMapping>,
    ) -> Result<Self, EvidenceValidationError> {
        for mapping in &mut mappings {
            mapping.canonicalize();
        }
        mappings.sort_by(|left, right| left.evidence_id.cmp(&right.evidence_id));
        let bundle = Self { run, mappings };
        bundle.validate().map(|()| bundle)
    }

    pub fn run(&self) -> &RunIdentity {
        &self.run
    }

    pub fn mappings(&self) -> &[EvidenceMapping] {
        &self.mappings
    }

    pub fn validate(&self) -> Result<(), EvidenceValidationError> {
        validate_bundle(self)
    }

    pub fn encode_json(&self) -> String {
        serde_json::to_string(self)
            .expect("a validated evidence bundle contains only JSON-serializable values")
    }

    pub fn parse_json(encoded: &str) -> Result<Self, EvidenceBundleParseError> {
        let parsed =
            serde_json::from_str::<Self>(encoded).map_err(EvidenceBundleParseError::Json)?;
        let canonical =
            Self::new(parsed.run, parsed.mappings).map_err(EvidenceBundleParseError::Validation)?;
        if canonical.encode_json() != encoded {
            return Err(EvidenceBundleParseError::Noncanonical);
        }
        Ok(canonical)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EvidenceMergeMode {
    Development,
    Release,
}

#[derive(Debug)]
pub enum EvidenceMergeError {
    Empty,
    InvalidBundle {
        index: usize,
        source: EvidenceValidationError,
    },
    MixedCommit {
        expected: GitCommit,
        actual: GitCommit,
        index: usize,
    },
    MixedCatalog {
        expected: EvidenceDigest,
        actual: EvidenceDigest,
        index: usize,
    },
    DirtyRelease {
        index: usize,
    },
    DuplicateRun {
        run_id: EvidenceDigest,
    },
}

#[derive(Debug)]
pub enum EvidenceBundleSetParseError {
    Json(serde_json::Error),
    Merge(EvidenceMergeError),
    SummaryMismatch,
    Noncanonical,
}

impl fmt::Display for EvidenceBundleSetParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(error) => write!(formatter, "invalid evidence bundle set JSON: {error}"),
            Self::Merge(error) => error.fmt(formatter),
            Self::SummaryMismatch => {
                formatter.write_str("evidence bundle set summary does not match its bundles")
            }
            Self::Noncanonical => {
                formatter.write_str("evidence bundle set JSON is not canonically encoded")
            }
        }
    }
}

impl std::error::Error for EvidenceBundleSetParseError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(error) => Some(error),
            Self::Merge(error) => Some(error),
            Self::SummaryMismatch | Self::Noncanonical => None,
        }
    }
}

impl fmt::Display for EvidenceMergeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => formatter.write_str("cannot merge an empty evidence bundle set"),
            Self::InvalidBundle { index, .. } => {
                write!(formatter, "evidence bundle {index} is invalid")
            }
            Self::MixedCommit {
                expected,
                actual,
                index,
            } => write!(
                formatter,
                "evidence bundle {index} records commit `{actual}` instead of `{expected}`"
            ),
            Self::MixedCatalog {
                expected,
                actual,
                index,
            } => write!(
                formatter,
                "evidence bundle {index} records catalog `{actual}` instead of `{expected}`"
            ),
            Self::DirtyRelease { index } => {
                write!(
                    formatter,
                    "release evidence bundle {index} records a dirty repository"
                )
            }
            Self::DuplicateRun { run_id } => {
                write!(formatter, "evidence bundle set replays run `{run_id}`")
            }
        }
    }
}

impl std::error::Error for EvidenceMergeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidBundle { source, .. } => Some(source),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvidenceBundleSet {
    mode: EvidenceMergeMode,
    repository_commit: GitCommit,
    catalog_digest: EvidenceDigest,
    bundles: Vec<EvidenceBundle>,
}

impl EvidenceBundleSet {
    pub fn merge(
        mode: EvidenceMergeMode,
        mut bundles: Vec<EvidenceBundle>,
    ) -> Result<Self, EvidenceMergeError> {
        let Some(first) = bundles.first() else {
            return Err(EvidenceMergeError::Empty);
        };
        let repository_commit = first.run.provenance.repository().commit().clone();
        let catalog_digest = first.run.provenance.catalog_digest().clone();
        for (index, bundle) in bundles.iter().enumerate() {
            bundle
                .validate()
                .map_err(|source| EvidenceMergeError::InvalidBundle { index, source })?;
            let provenance = bundle.run.provenance();
            if provenance.repository().commit() != &repository_commit {
                return Err(EvidenceMergeError::MixedCommit {
                    expected: repository_commit,
                    actual: provenance.repository().commit().clone(),
                    index,
                });
            }
            if provenance.catalog_digest() != &catalog_digest {
                return Err(EvidenceMergeError::MixedCatalog {
                    expected: catalog_digest,
                    actual: provenance.catalog_digest().clone(),
                    index,
                });
            }
            if mode == EvidenceMergeMode::Release && provenance.repository().is_dirty() {
                return Err(EvidenceMergeError::DirtyRelease { index });
            }
        }
        bundles.sort_by(|left, right| left.run.id.cmp(&right.run.id));
        for pair in bundles.windows(2) {
            if pair[0].run.id == pair[1].run.id {
                return Err(EvidenceMergeError::DuplicateRun {
                    run_id: pair[0].run.id.clone(),
                });
            }
        }
        Ok(Self {
            mode,
            repository_commit,
            catalog_digest,
            bundles,
        })
    }

    pub fn mode(&self) -> EvidenceMergeMode {
        self.mode
    }

    pub fn repository_commit(&self) -> &GitCommit {
        &self.repository_commit
    }

    pub fn catalog_digest(&self) -> &EvidenceDigest {
        &self.catalog_digest
    }

    pub fn bundles(&self) -> &[EvidenceBundle] {
        &self.bundles
    }

    pub fn encode_json(&self) -> String {
        serde_json::to_string(self)
            .expect("a validated evidence bundle set contains only JSON-serializable values")
    }

    pub fn parse_json(encoded: &str) -> Result<Self, EvidenceBundleSetParseError> {
        let parsed =
            serde_json::from_str::<Self>(encoded).map_err(EvidenceBundleSetParseError::Json)?;
        let summary_commit = parsed.repository_commit;
        let summary_catalog = parsed.catalog_digest;
        let canonical =
            Self::merge(parsed.mode, parsed.bundles).map_err(EvidenceBundleSetParseError::Merge)?;
        if canonical.repository_commit != summary_commit
            || canonical.catalog_digest != summary_catalog
        {
            return Err(EvidenceBundleSetParseError::SummaryMismatch);
        }
        if canonical.encode_json() != encoded {
            return Err(EvidenceBundleSetParseError::Noncanonical);
        }
        Ok(canonical)
    }
}
