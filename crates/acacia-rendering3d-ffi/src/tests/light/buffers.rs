use super::*;
use acacia_scripting_core::error_buffer::peek_last_error;

#[test]
fn probe_volume_get_null_out_names_the_slot() {
    crate::register();
    let status = acacia_probe_volume_get(FfiEntity(1), Out::null());
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "out: null pointer");
}
