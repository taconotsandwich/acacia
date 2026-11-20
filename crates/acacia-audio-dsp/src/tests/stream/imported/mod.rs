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
        None,
        &mut bytes,
    )
    .unwrap();
    bytes
}

#[test]
fn imported_audio_writes_current_format() {
    let bytes = imported_header();
    assert_eq!(
        u32::from_le_bytes(bytes[4..8].try_into().unwrap()),
        IMPORTED_AUDIO_VERSION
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
        "unsupported imported audio version {UNSUPPORTED_VERSION}; expected {IMPORTED_AUDIO_VERSION}"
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
            None,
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

#[test]
fn imported_soundfield_formats_roundtrip_and_reject_invalid_widths_or_tags() {
    for format in [
        None,
        Some(acacia_audio_core::AmbisonicFormat::Ambix),
        Some(acacia_audio_core::AmbisonicFormat::Fuma),
    ] {
        let mut bytes = Vec::new();
        write_imported_audio_header(
            AudioCodec::Wav,
            AudioClipLoadType::Buffer,
            48_000,
            4,
            1,
            3,
            format,
            &mut bytes,
        )
        .unwrap();
        bytes.extend([7, 8, 9]);
        let parsed = parse_imported_audio(&bytes).unwrap().unwrap();
        assert_eq!(parsed.ambisonic_format, format);
        assert_eq!(&*parsed.encoded, &[7, 8, 9]);
        if format.is_some() {
            bytes[20..24].copy_from_slice(&2u32.to_le_bytes());
            assert!(parse_imported_audio(&bytes).unwrap().is_err());
        }
        bytes[36..40].copy_from_slice(&3u32.to_le_bytes());
        assert!(parse_imported_audio(&bytes).unwrap().is_err());
    }
    let mut output = vec![42];
    assert!(
        write_imported_audio_header(
            AudioCodec::Wav,
            AudioClipLoadType::Buffer,
            48_000,
            2,
            1,
            0,
            Some(acacia_audio_core::AmbisonicFormat::Ambix),
            &mut output
        )
        .is_err()
    );
    assert_eq!(output, [42]);
}
