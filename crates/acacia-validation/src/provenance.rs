use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Deserializer, Serialize};

use crate::{
    EvidenceDigest,
    evidence_digest::canonical_digest,
    evidence_error::{EvidenceIssue, EvidenceValidationError, finish_validation},
    evidence_validation::validate_digest,
};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct GitCommit(String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitCommitError {
    value: String,
}

impl GitCommit {
    pub fn parse(value: impl Into<String>) -> Result<Self, GitCommitError> {
        let value = value.into();
        let canonical = matches!(value.len(), 40 | 64)
            && value
                .bytes()
                .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'));
        if canonical {
            Ok(Self(value))
        } else {
            Err(GitCommitError { value })
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for GitCommit {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl fmt::Display for GitCommitError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "Git commit `{}` is not a canonical 40- or 64-digit lowercase object ID",
            self.value
        )
    }
}

impl std::error::Error for GitCommitError {}

impl<'de> Deserialize<'de> for GitCommit {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::parse(value).map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepositoryState {
    commit: GitCommit,
    dirty: bool,
}

impl RepositoryState {
    pub const fn new(commit: GitCommit, dirty: bool) -> Self {
        Self { commit, dirty }
    }

    pub const fn commit(&self) -> &GitCommit {
        &self.commit
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    fn validate_into(&self, _issues: &mut Vec<EvidenceIssue>) {}
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolVersion {
    name: String,
    version: String,
}

impl ToolVersion {
    pub fn new(
        name: impl Into<String>,
        version: impl Into<String>,
    ) -> Result<Self, EvidenceValidationError> {
        let tool = Self {
            name: name.into(),
            version: version.into(),
        };
        let mut issues = Vec::new();
        tool.validate_into(&mut issues);
        finish_validation(issues).map(|()| tool)
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    fn validate_into(&self, issues: &mut Vec<EvidenceIssue>) {
        for (field, value) in [
            ("tool_versions.name", self.name.as_str()),
            ("tool_versions.version", self.version.as_str()),
        ] {
            if value.trim().is_empty() {
                issues.push(EvidenceIssue::MissingRunField { field });
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NamedDigest {
    name: String,
    digest: EvidenceDigest,
}

impl NamedDigest {
    pub fn new(
        name: impl Into<String>,
        digest: EvidenceDigest,
    ) -> Result<Self, EvidenceValidationError> {
        let named = Self {
            name: name.into(),
            digest,
        };
        let mut issues = Vec::new();
        named.validate_into("named_digest", &mut issues);
        finish_validation(issues).map(|()| named)
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn digest(&self) -> &EvidenceDigest {
        &self.digest
    }

    fn validate_into(&self, field: &'static str, issues: &mut Vec<EvidenceIssue>) {
        if self.name.trim().is_empty() {
            issues.push(EvidenceIssue::MissingRunField { field });
        }
        validate_digest(&self.digest, field, None, None, issues);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunProvenanceInput {
    pub repository: RepositoryState,
    pub catalog_digest: EvidenceDigest,
    pub host_triple: String,
    pub tool_versions: Vec<ToolVersion>,
    pub features: Vec<String>,
    pub seed: Option<u64>,
    pub fixture_digests: Vec<NamedDigest>,
    pub log_digests: Vec<NamedDigest>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunProvenance {
    repository: RepositoryState,
    catalog_digest: EvidenceDigest,
    host_triple: String,
    tool_versions: Vec<ToolVersion>,
    features: Vec<String>,
    seed: Option<u64>,
    fixture_digests: Vec<NamedDigest>,
    log_digests: Vec<NamedDigest>,
}

#[derive(Debug)]
pub enum RunProvenanceParseError {
    Json(serde_json::Error),
    Validation(EvidenceValidationError),
    Noncanonical,
}

impl fmt::Display for RunProvenanceParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(error) => write!(formatter, "invalid run provenance JSON: {error}"),
            Self::Validation(error) => error.fmt(formatter),
            Self::Noncanonical => {
                formatter.write_str("run provenance JSON is not canonically encoded")
            }
        }
    }
}

impl std::error::Error for RunProvenanceParseError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(error) => Some(error),
            Self::Validation(error) => Some(error),
            Self::Noncanonical => None,
        }
    }
}

impl RunProvenance {
    pub fn new(mut input: RunProvenanceInput) -> Result<Self, EvidenceValidationError> {
        input
            .tool_versions
            .sort_by(|left, right| left.name.cmp(&right.name));
        input.features.sort();
        input
            .fixture_digests
            .sort_by(|left, right| left.name.cmp(&right.name));
        input
            .log_digests
            .sort_by(|left, right| left.name.cmp(&right.name));
        let provenance = Self {
            repository: input.repository,
            catalog_digest: input.catalog_digest,
            host_triple: input.host_triple,
            tool_versions: input.tool_versions,
            features: input.features,
            seed: input.seed,
            fixture_digests: input.fixture_digests,
            log_digests: input.log_digests,
        };
        let mut issues = Vec::new();
        provenance.validate_into(&mut issues);
        finish_validation(issues).map(|()| provenance)
    }

    pub fn repository(&self) -> &RepositoryState {
        &self.repository
    }

    pub fn catalog_digest(&self) -> &EvidenceDigest {
        &self.catalog_digest
    }

    pub fn host_triple(&self) -> &str {
        &self.host_triple
    }

    pub fn tool_versions(&self) -> &[ToolVersion] {
        &self.tool_versions
    }

    pub fn features(&self) -> &[String] {
        &self.features
    }

    pub fn seed(&self) -> Option<u64> {
        self.seed
    }

    pub fn fixture_digests(&self) -> &[NamedDigest] {
        &self.fixture_digests
    }

    pub fn log_digests(&self) -> &[NamedDigest] {
        &self.log_digests
    }

    pub fn encode_json(&self) -> String {
        serde_json::to_string(self)
            .expect("validated run provenance contains only JSON-serializable values")
    }

    pub fn parse_json(encoded: &str) -> Result<Self, RunProvenanceParseError> {
        let parsed =
            serde_json::from_str::<Self>(encoded).map_err(RunProvenanceParseError::Json)?;
        let canonical = Self::new(RunProvenanceInput {
            repository: parsed.repository,
            catalog_digest: parsed.catalog_digest,
            host_triple: parsed.host_triple,
            tool_versions: parsed.tool_versions,
            features: parsed.features,
            seed: parsed.seed,
            fixture_digests: parsed.fixture_digests,
            log_digests: parsed.log_digests,
        })
        .map_err(RunProvenanceParseError::Validation)?;
        if canonical.encode_json() != encoded {
            return Err(RunProvenanceParseError::Noncanonical);
        }
        Ok(canonical)
    }

    pub(crate) fn digest(&self) -> EvidenceDigest {
        let dirty = if self.repository.dirty {
            "dirty"
        } else {
            "clean"
        };
        let seed = self
            .seed
            .map_or_else(|| "none".to_owned(), |seed| format!("some:{seed}"));
        let mut fields = vec![
            self.repository.commit.as_str().as_bytes(),
            dirty.as_bytes(),
            self.catalog_digest.as_str().as_bytes(),
            self.host_triple.as_bytes(),
            seed.as_bytes(),
        ];
        for tool in &self.tool_versions {
            fields.push(tool.name.as_bytes());
            fields.push(tool.version.as_bytes());
        }
        for feature in &self.features {
            fields.push(feature.as_bytes());
        }
        for fixture in &self.fixture_digests {
            fields.push(fixture.name.as_bytes());
            fields.push(fixture.digest.as_str().as_bytes());
        }
        for log in &self.log_digests {
            fields.push(log.name.as_bytes());
            fields.push(log.digest.as_str().as_bytes());
        }
        canonical_digest("acacia-validation-run-provenance", fields)
    }

    pub(crate) fn validate_into(&self, issues: &mut Vec<EvidenceIssue>) {
        self.repository.validate_into(issues);
        validate_digest(&self.catalog_digest, "catalog", None, None, issues);
        if self.host_triple.trim().is_empty() {
            issues.push(EvidenceIssue::MissingRunField {
                field: "host_triple",
            });
        }
        if self.tool_versions.is_empty() {
            issues.push(EvidenceIssue::MissingRunField {
                field: "tool_versions",
            });
        }
        for tool in &self.tool_versions {
            tool.validate_into(issues);
        }
        validate_unique(
            "tool_versions",
            self.tool_versions.iter().map(|tool| tool.name.as_str()),
            issues,
        );
        if self
            .features
            .iter()
            .any(|feature| feature.trim().is_empty())
        {
            issues.push(EvidenceIssue::MissingRunField { field: "features" });
        }
        validate_unique("features", self.features.iter().map(String::as_str), issues);
        validate_named_digests("fixture_digests", &self.fixture_digests, issues);
        if self.log_digests.is_empty() {
            issues.push(EvidenceIssue::MissingRunField {
                field: "log_digests",
            });
        }
        validate_named_digests("log_digests", &self.log_digests, issues);
    }
}

fn validate_named_digests(
    collection: &'static str,
    values: &[NamedDigest],
    issues: &mut Vec<EvidenceIssue>,
) {
    for value in values {
        value.validate_into(collection, issues);
    }
    validate_unique(
        collection,
        values.iter().map(|value| value.name.as_str()),
        issues,
    );
}

fn validate_unique<'a>(
    collection: &'static str,
    values: impl IntoIterator<Item = &'a str>,
    issues: &mut Vec<EvidenceIssue>,
) {
    let mut seen = BTreeSet::new();
    for value in values {
        if !seen.insert(value) {
            issues.push(EvidenceIssue::DuplicateRunProvenanceEntry {
                collection,
                value: value.to_owned(),
            });
        }
    }
}

#[cfg(test)]
pub(crate) fn test_run_provenance() -> RunProvenance {
    test_run_provenance_with_catalog(EvidenceDigest::from_bytes(b"test catalog"))
}

#[cfg(test)]
pub(crate) fn test_run_provenance_with_catalog(catalog_digest: EvidenceDigest) -> RunProvenance {
    RunProvenance::new(RunProvenanceInput {
        repository: RepositoryState::new(
            GitCommit::parse("1111111111111111111111111111111111111111").unwrap(),
            false,
        ),
        catalog_digest,
        host_triple: "test-host".to_owned(),
        tool_versions: vec![ToolVersion::new("rustc", "test-version").unwrap()],
        features: vec!["test-feature".to_owned()],
        seed: Some(7),
        fixture_digests: vec![
            NamedDigest::new("fixture", EvidenceDigest::from_bytes(b"fixture")).unwrap(),
        ],
        log_digests: vec![NamedDigest::new("log", EvidenceDigest::from_bytes(b"log")).unwrap()],
    })
    .unwrap()
}
