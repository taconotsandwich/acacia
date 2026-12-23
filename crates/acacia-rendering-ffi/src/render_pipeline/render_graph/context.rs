use acacia_ffi_abi::Out;
use acacia_render::{CameraClearMode, CameraSourceKind};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;

use super::{
    CAM_FLAG_HAS_ENTITY, CAM_FLAG_HAS_RENDERER, CAM_FLAG_IS_CAPTURE, CAM_FLAG_IS_MAIN, CTX_FLAG_HAS_CAMERA,
    CTX_FLAG_HAS_PREV_VIEW_PROJ, CTX_FLAG_HAS_VIEW_PROJ, CTX_FLAG_HISTORY_VALID, clear_last_graph_error,
    no_active_graph, with_active_graph,
};

/// Read scalar metadata and presence flags from the active [`RenderGraphContext`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_render_graph_context_get_info(
    out_frame_index: Out<'_, u64>,
    out_render_width: Out<'_, u32>,
    out_render_height: Out<'_, u32>,
    out_sample_count: Out<'_, u32>,
    out_flags: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        if out_frame_index.is_null()
            || out_render_width.is_null()
            || out_render_height.is_null()
            || out_sample_count.is_null()
            || out_flags.is_null()
        {
            set_last_error("context output pointer is null");
            return StatusCode::InvalidArgument;
        }
        with_active_graph(|entry| {
            let ctx = &entry.context;
            let mut flags = 0_u32;
            if ctx.history_valid {
                flags |= CTX_FLAG_HISTORY_VALID;
            }
            if ctx.camera.is_some() {
                flags |= CTX_FLAG_HAS_CAMERA;
            }
            if ctx.view_projection.is_some() {
                flags |= CTX_FLAG_HAS_VIEW_PROJ;
            }
            if ctx.previous_view_projection.is_some() {
                flags |= CTX_FLAG_HAS_PREV_VIEW_PROJ;
            }
            out_frame_index.write(ctx.frame_index);
            out_render_width.write(ctx.render_width);
            out_render_height.write(ctx.render_height);
            out_sample_count.write(ctx.sample_count);
            out_flags.write(flags);
            StatusCode::Ok
        })
        .unwrap_or_else(no_active_graph)
    })
}

/// Read view-projection matrices from the active [`RenderGraphContext`].
///
/// # Safety
/// `out_view_proj` and `out_prev_view_proj` each point to 16 writable `f32` elements.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_render_graph_context_get_matrices(
    out_view_proj: *mut f32,
    out_prev_view_proj: *mut f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        if out_view_proj.is_null() || out_prev_view_proj.is_null() {
            set_last_error("matrix output pointer is null");
            return StatusCode::InvalidArgument;
        }
        with_active_graph(|entry| {
            let vp = entry
                .context
                .view_projection
                .map_or([0.0_f32; 16], |m| m.to_cols_array());
            let prev_vp = entry
                .context
                .previous_view_projection
                .map_or([0.0_f32; 16], |m| m.to_cols_array());
            // SAFETY: caller guarantees each output pointer holds 16 writable floats.
            unsafe {
                std::ptr::copy_nonoverlapping(vp.as_ptr(), out_view_proj, 16);
                std::ptr::copy_nonoverlapping(prev_vp.as_ptr(), out_prev_view_proj, 16);
            }
            StatusCode::Ok
        })
        .unwrap_or_else(no_active_graph)
    })
}

/// Read camera metadata from the active [`RenderGraphContext`].
///
/// # Safety
/// `out_viewport` points to 4 writable `f32` elements and `out_renderer_id` points to 16 writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_render_graph_context_get_camera(
    out_entity: Out<'_, u64>,
    out_kind: Out<'_, i32>,
    out_pixel_width: Out<'_, u32>,
    out_pixel_height: Out<'_, u32>,
    out_culling_mask: Out<'_, u32>,
    out_clear_mode: Out<'_, u8>,
    out_flags: Out<'_, u8>,
    out_viewport: *mut f32,
    out_renderer_id: *mut u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        if out_entity.is_null()
            || out_kind.is_null()
            || out_pixel_width.is_null()
            || out_pixel_height.is_null()
            || out_culling_mask.is_null()
            || out_clear_mode.is_null()
            || out_flags.is_null()
            || out_viewport.is_null()
            || out_renderer_id.is_null()
        {
            set_last_error("camera output pointer is null");
            return StatusCode::InvalidArgument;
        }
        with_active_graph(|entry| {
            let Some(camera) = entry.context.camera.as_ref() else {
                set_last_error("active render graph context has no camera");
                return StatusCode::ReferenceNotFound;
            };
            let mut flags = 0_u8;
            let entity_bits = match camera.entity() {
                Some(entity) => {
                    flags |= CAM_FLAG_HAS_ENTITY;
                    u64::from(entity.index()) | (u64::from(entity.generation()) << 32)
                }
                None => 0,
            };
            if camera.is_main() {
                flags |= CAM_FLAG_IS_MAIN;
            }
            if camera.is_capture() {
                flags |= CAM_FLAG_IS_CAPTURE;
            }
            let kind = match camera.kind() {
                Some(CameraSourceKind::Camera3D) => 0_i32,
                Some(CameraSourceKind::Camera2D) => 1_i32,
                _ => -1_i32,
            };
            let clear_mode = match camera.clear_mode() {
                CameraClearMode::Sky => 0_u8,
                CameraClearMode::SolidColor => 1_u8,
                CameraClearMode::DepthOnly => 2_u8,
                CameraClearMode::DontClear => 3_u8,
            };
            let vp = camera.viewport();
            let viewport = [vp.x, vp.y, vp.width, vp.height];
            let renderer_bytes = match camera.renderer() {
                Some(id) => {
                    flags |= CAM_FLAG_HAS_RENDERER;
                    *acacia_core::engine::asset_id_as_bytes(&id)
                }
                None => [0_u8; 16],
            };
            out_entity.write(entity_bits);
            out_kind.write(kind);
            out_pixel_width.write(camera.pixel_width());
            out_pixel_height.write(camera.pixel_height());
            out_culling_mask.write(camera.culling_mask().value());
            out_clear_mode.write(clear_mode);
            out_flags.write(flags);
            // SAFETY: caller guarantees `out_viewport` (4 floats) and `out_renderer_id` (16 bytes).
            unsafe {
                std::ptr::copy_nonoverlapping(viewport.as_ptr(), out_viewport, 4);
                std::ptr::copy_nonoverlapping(renderer_bytes.as_ptr(), out_renderer_id, 16);
            }
            StatusCode::Ok
        })
        .unwrap_or_else(no_active_graph)
    })
}
