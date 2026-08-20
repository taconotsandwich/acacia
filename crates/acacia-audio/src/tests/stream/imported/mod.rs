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
