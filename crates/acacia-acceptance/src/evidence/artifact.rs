use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use acacia_validation::EvidenceDigest;

use super::model::is_canonical_evidence_id;

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ScenarioArtifactId(String);

impl ScenarioArtifactId {
    pub fn parse(value: impl Into<String>) -> Result<Self, ScenarioArtifactIdError> {
        let value = value.into();
        if is_canonical_evidence_id(&value) {
            Ok(Self(value))
        } else {
            Err(ScenarioArtifactIdError { value })
        }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ScenarioArtifactId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScenarioArtifactIdError {
    value: String,
}

impl fmt::Display for ScenarioArtifactIdError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "scenario artifact ID `{}` must be canonical lowercase dot/kebab-case",
            self.value
        )
    }
}

impl std::error::Error for ScenarioArtifactIdError {}

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ArtifactLogicalPath(String);

impl ArtifactLogicalPath {
    pub fn parse(value: impl Into<String>) -> Result<Self, ArtifactLogicalPathError> {
        let value = value.into();
        validate_logical_path(&value)?;
        Ok(Self(value))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ArtifactLogicalPath {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ArtifactLogicalPathError {
    Empty,
    Absolute,
    PlatformPrefix,
    PlatformSeparator,
    EmptySegment,
    CurrentDirectorySegment,
    ParentDirectorySegment,
    ControlCharacter,
}

impl fmt::Display for ArtifactLogicalPathError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => formatter.write_str("artifact logical path is empty"),
            Self::Absolute => formatter.write_str("artifact logical path must be relative"),
            Self::PlatformPrefix => {
                formatter.write_str("artifact logical path must not contain a platform prefix")
            }
            Self::PlatformSeparator => formatter
                .write_str("artifact logical path must use canonical forward-slash separators"),
            Self::EmptySegment => {
                formatter.write_str("artifact logical path contains an empty segment")
            }
            Self::CurrentDirectorySegment => {
                formatter.write_str("artifact logical path contains a current-directory segment")
            }
            Self::ParentDirectorySegment => {
                formatter.write_str("artifact logical path contains a parent-directory segment")
            }
            Self::ControlCharacter => {
                formatter.write_str("artifact logical path contains a control character")
            }
        }
    }
}

impl std::error::Error for ArtifactLogicalPathError {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ArtifactMediaType(String);

impl ArtifactMediaType {
    pub fn parse(value: impl Into<String>) -> Result<Self, ArtifactMediaTypeError> {
        let value = value.into();
        let Some((top_level, subtype)) = value.split_once('/') else {
            return Err(ArtifactMediaTypeError { value });
        };
        if subtype.contains('/')
            || !valid_media_type_token(top_level)
            || !valid_media_type_token(subtype)
        {
            return Err(ArtifactMediaTypeError { value });
        }
        Ok(Self(value))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ArtifactMediaType {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ArtifactMediaTypeError {
    value: String,
}

impl fmt::Display for ArtifactMediaTypeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "artifact media type `{}` must be a canonical lowercase type/subtype",
            self.value
        )
    }
}

impl std::error::Error for ArtifactMediaTypeError {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScenarioArtifact {
    id: ScenarioArtifactId,
    logical_path: ArtifactLogicalPath,
    media_type: ArtifactMediaType,
    bytes: Vec<u8>,
    byte_len: u64,
    digest: EvidenceDigest,
}

impl ScenarioArtifact {
    #[must_use]
    pub fn from_bytes(
        id: ScenarioArtifactId,
        logical_path: ArtifactLogicalPath,
        media_type: ArtifactMediaType,
        bytes: &[u8],
    ) -> Self {
        Self {
            id,
            logical_path,
            media_type,
            bytes: bytes.to_vec(),
            byte_len: u64::try_from(bytes.len()).expect("artifact byte length fits in u64"),
            digest: EvidenceDigest::from_bytes(bytes),
        }
    }

    #[must_use]
    pub const fn id(&self) -> &ScenarioArtifactId {
        &self.id
    }

    #[must_use]
    pub const fn logical_path(&self) -> &ArtifactLogicalPath {
        &self.logical_path
    }

    #[must_use]
    pub const fn media_type(&self) -> &ArtifactMediaType {
        &self.media_type
    }

    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    #[must_use]
    pub const fn byte_len(&self) -> u64 {
        self.byte_len
    }

    #[must_use]
    pub const fn digest(&self) -> &EvidenceDigest {
        &self.digest
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ScenarioArtifactSet {
    artifacts: BTreeMap<ScenarioArtifactId, ScenarioArtifact>,
}

impl ScenarioArtifactSet {
    pub fn new(artifacts: Vec<ScenarioArtifact>) -> Result<Self, ScenarioArtifactSetError> {
        let mut indexed = BTreeMap::new();
        let mut paths = BTreeSet::new();
        for artifact in artifacts {
            if indexed.contains_key(artifact.id()) {
                return Err(ScenarioArtifactSetError::DuplicateId(artifact.id().clone()));
            }
            if !paths.insert(artifact.logical_path().clone()) {
                return Err(ScenarioArtifactSetError::DuplicateLogicalPath(
                    artifact.logical_path().clone(),
                ));
            }
            indexed.insert(artifact.id().clone(), artifact);
        }
        Ok(Self { artifacts: indexed })
    }

    #[must_use]
    pub fn artifacts(&self) -> impl ExactSizeIterator<Item = &ScenarioArtifact> {
        self.artifacts.values()
    }

    #[must_use]
    pub fn get(&self, id: &ScenarioArtifactId) -> Option<&ScenarioArtifact> {
        self.artifacts.get(id)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ScenarioArtifactSetError {
    DuplicateId(ScenarioArtifactId),
    DuplicateLogicalPath(ArtifactLogicalPath),
}

impl fmt::Display for ScenarioArtifactSetError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateId(id) => {
                write!(
                    formatter,
                    "scenario artifact ID `{id}` was recorded more than once"
                )
            }
            Self::DuplicateLogicalPath(path) => write!(
                formatter,
                "scenario artifact logical path `{path}` was recorded more than once"
            ),
        }
    }
}

impl std::error::Error for ScenarioArtifactSetError {}

fn validate_logical_path(value: &str) -> Result<(), ArtifactLogicalPathError> {
    if value.is_empty() {
        return Err(ArtifactLogicalPathError::Empty);
    }
    if value.starts_with('/') || value.starts_with('\\') {
        return Err(ArtifactLogicalPathError::Absolute);
    }
    if value.contains('\\') {
        return Err(ArtifactLogicalPathError::PlatformSeparator);
    }
    if value.contains(':') {
        return Err(ArtifactLogicalPathError::PlatformPrefix);
    }
    for segment in value.split('/') {
        if segment.is_empty() {
            return Err(ArtifactLogicalPathError::EmptySegment);
        }
        if segment == "." {
            return Err(ArtifactLogicalPathError::CurrentDirectorySegment);
        }
        if segment == ".." {
            return Err(ArtifactLogicalPathError::ParentDirectorySegment);
        }
        if segment.chars().any(char::is_control) {
            return Err(ArtifactLogicalPathError::ControlCharacter);
        }
    }
    Ok(())
}

fn valid_media_type_token(value: &str) -> bool {
    !value.is_empty()
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || matches!(
                    byte,
                    b'!' | b'#' | b'$' | b'&' | b'^' | b'_' | b'.' | b'+' | b'-'
                )
        })
}
