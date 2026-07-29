use acacia_validation::EvidenceDigest;

use super::artifact::{
    ArtifactLogicalPath, ArtifactLogicalPathError, ArtifactMediaType, ScenarioArtifact,
    ScenarioArtifactId, ScenarioArtifactSet, ScenarioArtifactSetError,
};

fn artifact(id: &str, path: &str, bytes: &[u8]) -> ScenarioArtifact {
    ScenarioArtifact::from_bytes(
        ScenarioArtifactId::parse(id).unwrap(),
        ArtifactLogicalPath::parse(path).unwrap(),
        ArtifactMediaType::parse("application/octet-stream").unwrap(),
        bytes,
    )
}

#[test]
fn artifact_ids_and_media_types_are_canonical() {
    assert_eq!(
        ScenarioArtifactId::parse("runtime.frame-projection")
            .unwrap()
            .as_str(),
        "runtime.frame-projection"
    );
    for invalid in ["", "Runtime.frame", "runtime..frame", "runtime_frame"] {
        assert!(ScenarioArtifactId::parse(invalid).is_err(), "{invalid}");
    }

    assert_eq!(
        ArtifactMediaType::parse("application/vnd.acacia+json")
            .unwrap()
            .as_str(),
        "application/vnd.acacia+json"
    );
    for invalid in ["", "application", "Application/json", "application//json"] {
        assert!(ArtifactMediaType::parse(invalid).is_err(), "{invalid}");
    }
}

#[test]
fn artifact_logical_paths_reject_escape_and_platform_forms() {
    for (path, expected) in [
        ("", ArtifactLogicalPathError::Empty),
        ("/absolute/file", ArtifactLogicalPathError::Absolute),
        (
            "../outside",
            ArtifactLogicalPathError::ParentDirectorySegment,
        ),
        (
            "inside/../outside",
            ArtifactLogicalPathError::ParentDirectorySegment,
        ),
        (
            "inside/./file",
            ArtifactLogicalPathError::CurrentDirectorySegment,
        ),
        ("inside//file", ArtifactLogicalPathError::EmptySegment),
        ("inside\\file", ArtifactLogicalPathError::PlatformSeparator),
        ("C:/inside/file", ArtifactLogicalPathError::PlatformPrefix),
    ] {
        assert_eq!(
            ArtifactLogicalPath::parse(path).unwrap_err(),
            expected,
            "{path}"
        );
    }

    assert_eq!(
        ArtifactLogicalPath::parse("observations/frame-60.json")
            .unwrap()
            .as_str(),
        "observations/frame-60.json"
    );
}

#[test]
fn artifact_bytes_length_and_digest_are_computed_from_captured_bytes() {
    let bytes = b"captured artifact bytes";
    let artifact = artifact("capture", "captures/output.bin", bytes);

    assert_eq!(artifact.bytes(), bytes);
    assert_eq!(artifact.byte_len(), bytes.len() as u64);
    assert_eq!(artifact.digest(), &EvidenceDigest::from_bytes(bytes));
    assert_ne!(
        artifact.digest(),
        &EvidenceDigest::from_bytes(b"caller-authored digest")
    );
}

#[test]
fn artifact_inventory_rejects_duplicate_ids_and_paths() {
    let duplicate_id = ScenarioArtifactSet::new(vec![
        artifact("capture", "captures/a.bin", b"a"),
        artifact("capture", "captures/b.bin", b"b"),
    ])
    .unwrap_err();
    assert!(matches!(
        duplicate_id,
        ScenarioArtifactSetError::DuplicateId(_)
    ));

    let duplicate_path = ScenarioArtifactSet::new(vec![
        artifact("capture-a", "captures/output.bin", b"a"),
        artifact("capture-b", "captures/output.bin", b"b"),
    ])
    .unwrap_err();
    assert!(matches!(
        duplicate_path,
        ScenarioArtifactSetError::DuplicateLogicalPath(_)
    ));
}
