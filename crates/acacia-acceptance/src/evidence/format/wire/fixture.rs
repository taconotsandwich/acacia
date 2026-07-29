use acacia_validation::EvidenceDigest;
use serde::{Deserialize, Serialize};

use crate::{
    ArtifactLogicalPath, ArtifactMediaType, FixtureIdentity, FixtureSourceKind, ScenarioArtifact,
    ScenarioArtifactId,
};

use super::scalar::WireBytes;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum WireFixtureSourceKind {
    Local,
    Shared,
}

impl From<FixtureSourceKind> for WireFixtureSourceKind {
    fn from(value: FixtureSourceKind) -> Self {
        match value {
            FixtureSourceKind::Local => Self::Local,
            FixtureSourceKind::Shared => Self::Shared,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WireFixtureFile {
    pub(super) relative_path: String,
    pub(super) permission_mode: u32,
    pub(super) content: WireBytes,
}

impl WireFixtureFile {
    fn validate(&self) -> Result<(), String> {
        ArtifactLogicalPath::parse(&self.relative_path)
            .map_err(|error| format!("invalid fixture relative path: {error}"))?;
        if self.permission_mode > 0o7777 {
            return Err("fixture permission mode exceeds 0o7777".to_owned());
        }
        self.content.validate()
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WireFixture {
    pub(super) name: String,
    pub(super) source_kind: WireFixtureSourceKind,
    pub(super) source_digest: EvidenceDigest,
    pub(super) files: Vec<WireFixtureFile>,
}

impl WireFixture {
    pub(super) fn from_identity(value: &FixtureIdentity) -> Self {
        Self {
            name: value.name.clone(),
            source_kind: value.source_kind.into(),
            source_digest: value.content_digest.clone(),
            files: value
                .files
                .iter()
                .map(|file| WireFixtureFile {
                    relative_path: file.relative_path.clone(),
                    permission_mode: file.permission_mode,
                    content: WireBytes::from_bytes(&file.contents),
                })
                .collect(),
        }
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        if self.name.is_empty()
            || !self
                .name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        {
            return Err(
                "fixture name must contain only ASCII letters, digits, `-`, or `_`".to_owned(),
            );
        }
        if self.files.is_empty() {
            return Err("fixture file inventory must not be empty".to_owned());
        }
        let mut previous = None;
        let mut digest_input = Vec::new();
        for file in &self.files {
            file.validate()?;
            if previous.is_some_and(|path: &str| path >= file.relative_path.as_str()) {
                return Err("fixture files must be strictly ordered by relative path".to_owned());
            }
            previous = Some(file.relative_path.as_str());
            push_field(&mut digest_input, file.relative_path.as_bytes());
            push_field(&mut digest_input, &file.permission_mode.to_be_bytes());
            let bytes = super::super::codec::decode_base64(&file.content.base64)
                .map_err(|error| error.to_string())?;
            push_field(&mut digest_input, &bytes);
        }
        push_field(
            &mut digest_input,
            &u64::try_from(self.files.len())
                .map_err(|_| "fixture file count exceeds u64".to_owned())?
                .to_be_bytes(),
        );
        if EvidenceDigest::from_bytes(&digest_input) != self.source_digest {
            return Err("fixture source digest does not match its file inventory".to_owned());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WireArtifact {
    pub(super) artifact_id: String,
    pub(super) logical_path: String,
    pub(super) media_type: String,
    pub(super) content: WireBytes,
}

impl WireArtifact {
    pub(super) fn from_artifact(value: &ScenarioArtifact) -> Self {
        debug_assert_eq!(
            value.byte_len(),
            u64::try_from(value.bytes().len()).expect("artifact byte length fits in u64")
        );
        debug_assert_eq!(value.digest(), &EvidenceDigest::from_bytes(value.bytes()));
        Self {
            artifact_id: value.id().as_str().to_owned(),
            logical_path: value.logical_path().as_str().to_owned(),
            media_type: value.media_type().as_str().to_owned(),
            content: WireBytes::from_bytes(value.bytes()),
        }
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        ScenarioArtifactId::parse(&self.artifact_id)
            .map_err(|error| format!("invalid scenario artifact ID: {error}"))?;
        ArtifactLogicalPath::parse(&self.logical_path)
            .map_err(|error| format!("invalid scenario artifact path: {error}"))?;
        ArtifactMediaType::parse(&self.media_type)
            .map_err(|error| format!("invalid scenario artifact media type: {error}"))?;
        self.content.validate()
    }
}

fn push_field(output: &mut Vec<u8>, value: &[u8]) {
    output.extend_from_slice(&(value.len() as u64).to_be_bytes());
    output.extend_from_slice(value);
}
