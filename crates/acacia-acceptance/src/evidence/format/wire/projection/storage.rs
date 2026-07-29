use crate::{ArtifactLogicalPath, ArtifactMediaType, FixtureSourceKind, ScenarioArtifactId};

use super::super::fixture::{WireArtifact, WireFixture, WireFixtureFile, WireFixtureSourceKind};
use super::super::scalar::WireBytes;
use super::{
    QualificationArtifact, QualificationBytes, QualificationFixture, QualificationFixtureFile,
};

pub(in crate::evidence::format::wire) fn fixture(
    value: &WireFixture,
) -> Result<QualificationFixture, String> {
    Ok(QualificationFixture {
        name: value.name.clone(),
        source_kind: fixture_source(value.source_kind),
        source_digest: value.source_digest.clone(),
        files: value
            .files
            .iter()
            .map(fixture_file)
            .collect::<Result<_, _>>()?,
    })
}

fn fixture_file(value: &WireFixtureFile) -> Result<QualificationFixtureFile, String> {
    Ok(QualificationFixtureFile {
        relative_path: value.relative_path.clone(),
        permission_mode: value.permission_mode,
        content: bytes(&value.content)?,
    })
}

pub(in crate::evidence::format::wire) fn artifact(
    value: &WireArtifact,
) -> Result<QualificationArtifact, String> {
    Ok(QualificationArtifact {
        artifact_id: ScenarioArtifactId::parse(&value.artifact_id)
            .map_err(|error| error.to_string())?,
        logical_path: ArtifactLogicalPath::parse(&value.logical_path)
            .map_err(|error| error.to_string())?,
        media_type: ArtifactMediaType::parse(&value.media_type)
            .map_err(|error| error.to_string())?,
        content: bytes(&value.content)?,
    })
}

fn bytes(value: &WireBytes) -> Result<QualificationBytes, String> {
    Ok(QualificationBytes {
        declared_length: value.byte_length,
        digest: value.digest.clone(),
        bytes: super::super::super::codec::decode_base64(&value.base64)
            .map_err(|error| error.to_string())?,
    })
}

pub(in crate::evidence::format::wire) const fn fixture_source(
    value: WireFixtureSourceKind,
) -> FixtureSourceKind {
    match value {
        WireFixtureSourceKind::Local => FixtureSourceKind::Local,
        WireFixtureSourceKind::Shared => FixtureSourceKind::Shared,
    }
}
