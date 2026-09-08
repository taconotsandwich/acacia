use super::*;

#[test]
fn v1_header_carries_magic_version_and_payload_length() {
    let encoded = encode_canonical_video_artifact_v1(b"media");

    assert_eq!(&encoded[..4], CANONICAL_VIDEO_ARTIFACT_MAGIC);
    assert_eq!(
        u32::from_le_bytes(encoded[4..8].try_into().unwrap()),
        CANONICAL_VIDEO_ARTIFACT_V1
    );
    assert_eq!(u64::from_le_bytes(encoded[8..16].try_into().unwrap()), 5);
    assert_eq!(
        parse_canonical_video_artifact(&encoded)
            .expect("the artifact magic is present")
            .expect("v1 parses"),
        b"media"
    );
}

#[test]
fn loose_media_is_not_mistaken_for_an_artifact() {
    assert!(parse_canonical_video_artifact(b"raw webm bytes").is_none());
}

#[test]
fn newer_and_pre_v1_artifacts_name_both_versions() {
    for (version, expected_text) in [
        (0_u32, "version 0 is unsupported; expected version 1"),
        (2_u32, "version 2 is newer than supported version 1"),
    ] {
        let mut encoded = encode_canonical_video_artifact_v1(b"media");
        encoded[4..8].copy_from_slice(&version.to_le_bytes());
        let error = parse_canonical_video_artifact(&encoded)
            .expect("the artifact magic is present")
            .expect_err("only canonical artifact v1 is supported")
            .to_string();
        assert!(error.contains(expected_text), "{error}");
    }
}

#[test]
fn malformed_payload_ranges_are_refused() {
    let encoded = encode_canonical_video_artifact_v1(b"media");

    let truncated = parse_canonical_video_artifact(&encoded[..encoded.len() - 1])
        .expect("the artifact magic is present")
        .expect_err("the declared payload is incomplete")
        .to_string();
    assert!(
        truncated.contains("declared 5 bytes, found 4"),
        "{truncated}"
    );

    let mut trailing = encoded;
    trailing.push(0);
    let trailing = parse_canonical_video_artifact(&trailing)
        .expect("the artifact magic is present")
        .expect_err("trailing bytes are not part of v1")
        .to_string();
    assert!(trailing.contains("1 trailing bytes"), "{trailing}");
}
