use super::*;

#[test]
fn header_carries_magic_and_payload_length() {
    let encoded = encode_canonical_video_artifact(b"media");

    assert_eq!(&encoded[..4], CANONICAL_VIDEO_ARTIFACT_MAGIC);
    assert_eq!(u64::from_le_bytes(encoded[8..16].try_into().unwrap()), 5);
    assert_eq!(
        parse_canonical_video_artifact(&encoded)
            .expect("the artifact magic is present")
            .expect("artifact parses"),
        b"media"
    );
}

#[test]
fn loose_media_is_not_mistaken_for_an_artifact() {
    assert!(parse_canonical_video_artifact(b"raw webm bytes").is_none());
}

#[test]
fn unsupported_artifact_versions_name_both_versions() {
    let mut encoded = encode_canonical_video_artifact(b"media");
    let unsupported = CANONICAL_VIDEO_ARTIFACT_VERSION + 1;
    encoded[4..8].copy_from_slice(&unsupported.to_le_bytes());
    let error = parse_canonical_video_artifact(&encoded)
        .expect("the artifact magic is present")
        .expect_err("only the active canonical artifact version is supported")
        .to_string();
    assert!(
        error.contains(&format!(
            "canonical video artifact: unsupported version {unsupported}; expected {CANONICAL_VIDEO_ARTIFACT_VERSION}"
        )),
        "{error}"
    );
}

#[test]
fn malformed_payload_ranges_are_refused() {
    let encoded = encode_canonical_video_artifact(b"media");

    let truncated = parse_canonical_video_artifact(&encoded[..encoded.len() - 1])
        .expect("the artifact magic is present")
        .expect_err("the declared payload is incomplete")
        .to_string();
    assert!(truncated.contains("declared 5 bytes, found 4"), "{truncated}");

    let mut trailing = encoded;
    trailing.push(0);
    let trailing = parse_canonical_video_artifact(&trailing)
        .expect("the artifact magic is present")
        .expect_err("trailing bytes are outside the payload")
        .to_string();
    assert!(trailing.contains("1 trailing bytes"), "{trailing}");
}
