use acacia_validation::EvidenceDigest;

use super::*;

#[test]
fn java_helpers_reject_missing_and_changed_source_bytes() {
    let root = tempfile::tempdir().unwrap();
    let mut files = Vec::new();
    for (name, _) in REVIEWED_SOURCE_DIGESTS {
        let source = std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../acacia-audio/platform/android/com/acacia/audio")
                .join(name),
        )
        .unwrap();
        let path = bundled_path(name);
        let destination = root.path().join(&path);
        std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
        std::fs::write(destination, &source).unwrap();
        files.push(PlatformFileArtifact {
            path,
            byte_length: u64::try_from(source.len()).unwrap(),
            digest: EvidenceDigest::from_bytes(&source),
        });
    }
    validate(root.path(), &files).unwrap();
    assert!(
        validate(root.path(), &files[1..])
            .unwrap_err()
            .contains("missing")
    );

    let changed = b"package com.acacia.audio; class AudioFocus {}";
    std::fs::write(root.path().join(&files[0].path), changed).unwrap();
    files[0].byte_length = u64::try_from(changed.len()).unwrap();
    files[0].digest = EvidenceDigest::from_bytes(changed);
    assert!(
        validate(root.path(), &files)
            .unwrap_err()
            .contains("differs from the reviewed bytes")
    );
}
