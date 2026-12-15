use super::*;

#[test]
fn result_release_rejects_double_destroy_and_stale_pointers() {
    let boxed = vec![1_u8, 2, 3, 4].into_boxed_slice();
    let (ptr, len) = RESULTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .store(boxed)
        .expect("slot");
    assert_eq!(acacia_ui_presentation_result_release(ptr, len as i32), StatusCode::Ok);
    assert_eq!(
        acacia_ui_presentation_result_release(ptr, len as i32),
        StatusCode::InvalidHandle
    );
    assert_eq!(
        acacia_ui_presentation_result_release(std::ptr::null_mut(), 0),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_ui_presentation_result_release(std::ptr::null_mut(), 4),
        StatusCode::InvalidArgument
    );
    let forged = core::ptr::without_provenance_mut::<u8>(0x1234_5678);
    assert_eq!(
        acacia_ui_presentation_result_release(forged, 4),
        StatusCode::InvalidHandle
    );
}
