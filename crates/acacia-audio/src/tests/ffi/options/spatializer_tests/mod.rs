use super::*;

#[test]
fn spatializer_name_is_copied_before_the_callers_buffer_expires() {
    let mut bytes = b"user-renderer".to_vec();
    let mut ffi = FfiAudioPlayOptions {
        flags: PLAY_OPT_SPATIALIZER,
        spatializer_name: bytes.as_ptr(),
        spatializer_length: bytes.len() as u32,
        ..Default::default()
    };
    let options = unsafe { resolve_play_options(&ffi, None, false) }.unwrap();
    bytes.fill(0xff);
    assert_eq!(options.spatializer.as_deref(), Some("user-renderer"));
    assert!(unsafe { resolve_play_options(&ffi, None, false) }.is_err());
    ffi.spatializer_length = 257;
    assert!(unsafe { resolve_play_options(&ffi, None, false) }.is_err());
    ffi.spatializer_length = 4;
    ffi.spatializer_name = std::ptr::null();
    assert!(unsafe { resolve_play_options(&ffi, None, false) }.is_err());
}
