use acacia_render::script_feature::MAX_PASS_BUFFER_BYTES;
use acacia_scripting_core::StatusCode;

use super::{
    acacia_render_pipeline_frame_execute_passes, acacia_render_pipeline_frame_render_camera,
    acacia_render_pipeline_frame_render_cameras,
};

#[test]
fn frame_exports_reject_calls_outside_active_frame() {
    assert_eq!(acacia_render_pipeline_frame_render_cameras(), StatusCode::NotReady);
    assert_eq!(
        acacia_render_pipeline_frame_render_camera(0, 0, 0, 0),
        StatusCode::NotReady
    );
    assert_eq!(
        acacia_render_pipeline_frame_render_camera(-1, 1, 1, 0),
        StatusCode::NotReady
    );
    // SAFETY: empty slice with null pointer is valid per contract.
    unsafe {
        assert_eq!(
            acacia_render_pipeline_frame_execute_passes(std::ptr::null(), 0),
            StatusCode::NotReady
        );
    }
    let dummy = [0_u8; 4];
    // SAFETY: dummy buffer is 4 readable bytes.
    unsafe {
        assert_eq!(
            acacia_render_pipeline_frame_execute_passes(dummy.as_ptr(), dummy.len() as i32),
            StatusCode::NotReady
        );
    }
}

#[test]
fn frame_exports_validate_boundary_arguments_before_frame_lookup() {
    assert_eq!(
        acacia_render_pipeline_frame_render_camera(0, 0, 2, 0),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_render_pipeline_frame_render_camera(0, 0, 1, 99),
        StatusCode::InvalidArgument
    );
    // SAFETY: boundary validation rejects negative, oversize, and null non-empty spans before dereference.
    unsafe {
        assert_eq!(
            acacia_render_pipeline_frame_execute_passes(std::ptr::null(), -1),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_render_pipeline_frame_execute_passes(std::ptr::null(), (MAX_PASS_BUFFER_BYTES + 1) as i32),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_render_pipeline_frame_execute_passes(std::ptr::null(), 4),
            StatusCode::InvalidArgument
        );
    }
}
