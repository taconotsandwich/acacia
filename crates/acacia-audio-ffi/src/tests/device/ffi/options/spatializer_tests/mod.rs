use super::*;

#[test]
fn spatializer_name_is_copied_out_of_the_callers_bytes() {
    let ffi = FfiAudioPlayOptions {
        flags: PLAY_OPT_SPATIALIZER,
        ..Default::default()
    };
    let resolve = |bytes: &[u8]| {
        resolve_play_options(
            Some(&ffi),
            bytes,
            None,
            &[],
            Default::default(),
            None,
            None,
            &[],
            None,
            false,
            &acacia_audio_core::AudioMemory::default(),
        )
    };
    let mut bytes = b"user-renderer".to_vec();
    let options = resolve(&bytes).unwrap();
    bytes.fill(0xff);
    assert_eq!(
        options
            .spatializer
            .as_ref()
            .map(acacia_audio_spatial::AudioSpatializer::name),
        Some("user-renderer")
    );
    assert!(resolve(&bytes).is_err());
    assert!(resolve(&[b'a'; 257]).is_err());
    assert!(resolve(&[]).is_err());
    assert!(resolve(b"   ").is_err());
}

#[test]
fn spatializer_bytes_are_ignored_without_the_flag() {
    let ffi = FfiAudioPlayOptions::default();
    let options = resolve_play_options(
        Some(&ffi),
        b"user-renderer",
        None,
        &[],
        Default::default(),
        None,
        None,
        &[],
        None,
        false,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    assert_eq!(options.spatializer, None);
}
