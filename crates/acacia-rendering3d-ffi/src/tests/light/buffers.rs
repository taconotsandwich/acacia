use super::*;
use acacia_scripting_core::error_buffer::peek_last_error;

#[test]
fn lightmap_values_negative_length_names_the_buffer_before_the_handle() {
    crate::register();
    // SAFETY: the buffer is null, and the export rejects the negative length first.
    let count = unsafe { acacia_lightmap_data_values(0, Out::null(), std::ptr::null_mut(), -1) };
    assert_eq!(count, -1);
    assert_eq!(peek_last_error(), "out_ptr: negative length -1");
}

#[test]
fn probe_volume_get_null_out_names_the_slot() {
    crate::register();
    let status = acacia_probe_volume_get(FfiEntity(1), Out::null());
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "out: null pointer");
}

#[test]
fn probe_volume_set_null_data_names_the_input() {
    crate::register();
    let status = acacia_probe_volume_set(FfiEntity(1), None);
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "data: null pointer");
}
