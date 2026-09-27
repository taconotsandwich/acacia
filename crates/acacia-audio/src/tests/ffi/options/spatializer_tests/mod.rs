use super::*;

#[test]
fn spatializer_name_is_copied_out_of_the_callers_bytes() {
    let ffi = FfiAudioPlayOptions {
        flags: PLAY_OPT_SPATIALIZER,
        ..Default::default()
    };
    let mut bytes = b"user-renderer".to_vec();
    let options = resolve_play_options(Some(&ffi), &bytes, None, &[], None, false).unwrap();
    bytes.fill(0xff);
    assert_eq!(options.spatializer.as_deref(), Some("user-renderer"));
    assert!(resolve_play_options(Some(&ffi), &bytes, None, &[], None, false).is_err());
    assert!(resolve_play_options(Some(&ffi), &[b'a'; 257], None, &[], None, false).is_err());
    assert!(resolve_play_options(Some(&ffi), &[], None, &[], None, false).is_err());
    assert!(resolve_play_options(Some(&ffi), b"   ", None, &[], None, false).is_err());
}

#[test]
fn spatializer_bytes_are_ignored_without_the_flag() {
    let ffi = FfiAudioPlayOptions::default();
    let options =
        resolve_play_options(Some(&ffi), b"user-renderer", None, &[], None, false).unwrap();
    assert_eq!(options.spatializer, None);
}
