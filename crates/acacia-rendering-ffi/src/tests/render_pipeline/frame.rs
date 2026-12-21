use acacia_scripting_core::StatusCode;

use super::{
    acacia_render_pipeline_frame_abort_graph, acacia_render_pipeline_frame_begin_graph,
    acacia_render_pipeline_frame_execute_graph, acacia_render_pipeline_frame_render_camera,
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
    assert_eq!(acacia_render_pipeline_frame_begin_graph(), StatusCode::NotReady);
    assert_eq!(acacia_render_pipeline_frame_execute_graph(), StatusCode::NotReady);
    acacia_render_pipeline_frame_abort_graph();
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
}
