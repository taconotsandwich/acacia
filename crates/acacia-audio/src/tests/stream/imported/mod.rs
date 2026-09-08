use super::*;

fn imported_header() -> Vec<u8> {
    let mut bytes = Vec::new();
    write_imported_audio_header(
        AudioCodec::Wav,
        AudioClipLoadType::Buffer,
        48_000,
        2,
        0,
        0,
        &mut bytes,
    )
    .unwrap();
    bytes
}

#[test]
fn imported_audio_writes_v1() {
    let bytes = imported_header();
    assert_eq!(
        u32::from_le_bytes(bytes[4..8].try_into().unwrap()),
        IMPORTED_AUDIO_VERSION_V1
    );
    assert!(parse_imported_audio(&bytes).unwrap().is_ok());
}

#[test]
fn imported_audio_rejects_unsupported_version() {
    const UNSUPPORTED_VERSION: u32 = u32::MAX;
    let mut bytes = imported_header();
    bytes[4..8].copy_from_slice(&UNSUPPORTED_VERSION.to_le_bytes());
    let error = parse_imported_audio(&bytes).unwrap().unwrap_err();
    assert!(error.to_string().contains(&format!(
        "unsupported imported audio version {UNSUPPORTED_VERSION}; expected v1"
    )));
}

#[test]
fn codec_tags_round_trip_without_moving_existing_values() {
    let cases = [
        (AudioCodec::Wav, 0u32),
        (AudioCodec::Vorbis, 1),
        (AudioCodec::Opus, 2),
        (AudioCodec::Flac, 3),
        (AudioCodec::Qoa, 4),
        (AudioCodec::Mp3, 5),
    ];
    for (codec, tag) in cases {
        let mut bytes = Vec::new();
        write_imported_audio_header(
            codec,
            AudioClipLoadType::Buffer,
            48_000,
            2,
            0,
            0,
            &mut bytes,
        )
        .unwrap();
        assert_eq!(u32::from_le_bytes(bytes[8..12].try_into().unwrap()), tag);
        assert_eq!(parse_imported_audio(&bytes).unwrap().unwrap().codec, codec);
    }
}

#[test]
fn unknown_codec_tag_keeps_exact_error_text() {
    let mut bytes = imported_header();
    bytes[8..12].copy_from_slice(&99u32.to_le_bytes());
    let error = parse_imported_audio(&bytes).unwrap().unwrap_err();
    match error {
        AudioError::Decode(message) => {
            assert_eq!(message, "unsupported imported audio codec 99");
        }
        other => panic!("unexpected error: {other}"),
    }
}
