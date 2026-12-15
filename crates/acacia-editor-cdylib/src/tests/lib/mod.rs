use acacia_editor_ffi::acacia_editor_host_destroy;
use acacia_scripting_core::StatusCode;

#[test]
fn cdylib_host_create_and_destroy_round_trip() {
    let host = crate::acacia_editor_host_create();
    assert_ne!(host, 0);
    assert_eq!(acacia_editor_host_destroy(host), StatusCode::Ok);
    assert_eq!(acacia_editor_host_destroy(host), StatusCode::InvalidHandle);
}
