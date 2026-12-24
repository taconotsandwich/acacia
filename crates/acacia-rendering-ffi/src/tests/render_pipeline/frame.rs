use acacia_ffi_abi::Out;
use acacia_scripting_core::StatusCode;

use super::super::events::{acacia_render_pipeline_event_get_camera, acacia_render_pipeline_events_set_callback};
use super::{
    acacia_render_pipeline_frame_abort_graph, acacia_render_pipeline_frame_begin_graph,
    acacia_render_pipeline_frame_cull, acacia_render_pipeline_frame_execute_graph,
    acacia_render_pipeline_frame_render_camera, acacia_render_pipeline_frame_render_cameras,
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

    let identity = glam::Mat4::IDENTITY.to_cols_array();
    let mut count = 0_i32;
    // SAFETY: `identity` holds 16 readable floats; `count` is writable.
    let status = unsafe {
        acacia_render_pipeline_frame_cull(
            identity.as_ptr(),
            identity.as_ptr(),
            u32::MAX,
            0,
            0,
            0,
            std::ptr::null_mut(),
            0,
            Out::from(&mut count),
        )
    };
    assert_eq!(status, StatusCode::NotReady);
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

    let identity = glam::Mat4::IDENTITY.to_cols_array();
    let mut nan_mat = identity;
    nan_mat[0] = f32::NAN;
    let mut count = 0_i32;
    // SAFETY: pointer checks run before dereference; valid arrays have 16 floats.
    unsafe {
        assert_eq!(
            acacia_render_pipeline_frame_cull(
                std::ptr::null(),
                identity.as_ptr(),
                u32::MAX,
                0,
                0,
                0,
                std::ptr::null_mut(),
                0,
                Out::from(&mut count),
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_render_pipeline_frame_cull(
                nan_mat.as_ptr(),
                identity.as_ptr(),
                u32::MAX,
                0,
                0,
                0,
                std::ptr::null_mut(),
                0,
                Out::from(&mut count),
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_render_pipeline_frame_cull(
                identity.as_ptr(),
                identity.as_ptr(),
                u32::MAX,
                0,
                0,
                0,
                std::ptr::null_mut(),
                4,
                Out::from(&mut count),
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_render_pipeline_frame_cull(
                identity.as_ptr(),
                identity.as_ptr(),
                u32::MAX,
                0,
                0,
                0,
                std::ptr::null_mut(),
                -1,
                Out::from(&mut count),
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_render_pipeline_frame_cull(
                identity.as_ptr(),
                identity.as_ptr(),
                u32::MAX,
                2,
                0,
                0,
                std::ptr::null_mut(),
                0,
                Out::from(&mut count),
            ),
            StatusCode::InvalidArgument
        );
    }

    let mut entity = 0_u64;
    let mut kind = 0_i32;
    let mut width = 0_u32;
    let mut height = 0_u32;
    let mut mask = 0_u32;
    let mut clear_mode = 0_u8;
    let mut flags = 0_u8;
    let mut viewport = [0.0_f32; 4];
    let mut renderer_id = [0_u8; 16];
    assert_eq!(
        // SAFETY: a null callback is never called.
        unsafe { acacia_render_pipeline_events_set_callback(None) },
        StatusCode::NotReady
    );
    assert_eq!(
        acacia_render_pipeline_event_get_camera(
            Out::from(&mut entity),
            Out::from(&mut kind),
            Out::from(&mut width),
            Out::from(&mut height),
            Out::from(&mut mask),
            Out::from(&mut clear_mode),
            Out::from(&mut flags),
            Out::from(&mut viewport),
            Out::from(&mut renderer_id),
        ),
        StatusCode::NotReady
    );
    assert_eq!(
        acacia_render_pipeline_event_get_camera(
            Out::null(),
            Out::from(&mut kind),
            Out::from(&mut width),
            Out::from(&mut height),
            Out::from(&mut mask),
            Out::from(&mut clear_mode),
            Out::from(&mut flags),
            Out::from(&mut viewport),
            Out::from(&mut renderer_id),
        ),
        StatusCode::InvalidArgument
    );
}

#[test]
fn a_cull_refuses_a_misaligned_matrix_or_entity_buffer() {
    let floats = [0.0_f32; 17];
    let mut entities = [0_u64; 2];
    let matrix = floats.as_ptr();
    let misaligned_matrix = matrix.wrapping_byte_add(1);
    let misaligned_entities = entities.as_mut_ptr().wrapping_byte_add(1);
    let cull = |view, projection, out_entities| {
        let mut count = 0_i32;
        // SAFETY: each pointer has room for what the export reads or writes
        // through it: 16 floats behind a matrix, one `u64` behind the entities.
        unsafe {
            acacia_render_pipeline_frame_cull(
                view,
                projection,
                u32::MAX,
                0,
                0,
                0,
                out_entities,
                1,
                Out::from(&mut count),
            )
        }
    };
    let aligned_entities = entities.as_mut_ptr();

    assert_eq!(
        cull(misaligned_matrix, matrix, aligned_entities),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        cull(matrix, misaligned_matrix, aligned_entities),
        StatusCode::InvalidArgument
    );
    assert_eq!(cull(matrix, matrix, misaligned_entities), StatusCode::InvalidArgument);
    assert_eq!(cull(matrix, matrix, aligned_entities), StatusCode::NotReady);
}
