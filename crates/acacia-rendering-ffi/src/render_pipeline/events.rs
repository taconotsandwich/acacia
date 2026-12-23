use std::cell::RefCell;
use std::sync::Arc;

use acacia_ffi_abi::Out;
use acacia_render::engine::{
    RenderPipelineEventCallback, clear_render_pipeline_event_host, install_render_pipeline_event_host,
};
use acacia_render::{AcaciaRenderCamera, CameraClearMode, CameraSourceKind, RenderPipelineEvent};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;

const CAM_FLAG_HAS_ENTITY: u8 = 1 << 0;
const CAM_FLAG_IS_MAIN: u8 = 1 << 1;
const CAM_FLAG_IS_CAPTURE: u8 = 1 << 2;
const CAM_FLAG_HAS_RENDERER: u8 = 1 << 3;

/// Native-to-managed trampoline signature invoked for each [`RenderPipelineEvent`].
pub type RenderPipelineEventFfiFn = unsafe extern "C" fn(kind: u8, has_camera: u8);

thread_local! {
    static ACTIVE_EVENT_CAMERAS: RefCell<Vec<Option<AcaciaRenderCamera>>> = const { RefCell::new(Vec::new()) };
}

struct EventCameraGuard {
    depth: usize,
}

impl Drop for EventCameraGuard {
    fn drop(&mut self) {
        let _ = ACTIVE_EVENT_CAMERAS.try_with(|stack| {
            let mut stack = stack.borrow_mut();
            debug_assert_eq!(
                stack.len(),
                self.depth + 1,
                "active render pipeline event camera popped out of order"
            );
            stack.truncate(self.depth);
        });
    }
}

struct FfiRenderPipelineEventHost {
    callback: RenderPipelineEventFfiFn,
}

impl RenderPipelineEventCallback for FfiRenderPipelineEventHost {
    fn on_event(&self, event: &RenderPipelineEvent) {
        let camera = event.camera().cloned();
        let has_camera = u8::from(camera.is_some());
        let depth = ACTIVE_EVENT_CAMERAS.with(|stack| {
            let mut stack = stack.borrow_mut();
            stack.push(camera);
            stack.len() - 1
        });
        let _guard = EventCameraGuard { depth };
        // SAFETY: Caller registered a valid `extern "C"` callback function pointer
        // that never unwinds across the FFI boundary.
        unsafe {
            (self.callback)(event.kind() as u8, has_camera);
        }
    }
}

/// Install or clear (when `None`) the native-to-managed callback invoked for
/// [`acacia_render::RenderPipelineEvents`].
///
/// # Safety
///
/// When `Some`, `callback` must be a valid `extern "C"` function pointer that
/// remains valid until cleared and never unwinds across the FFI boundary.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_render_pipeline_events_set_callback(
    callback: Option<RenderPipelineEventFfiFn>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        match with_world_mut(|world| {
            match callback {
                Some(callback) => {
                    install_render_pipeline_event_host(world, Arc::new(FfiRenderPipelineEventHost { callback }));
                }
                None => {
                    clear_render_pipeline_event_host(world);
                }
            }
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::NotReady
            }
        }
    })
}

/// Read the camera snapshot for the active [`RenderPipelineEvent`] callback on
/// this thread.
///
/// # Safety
///
/// `out_viewport` points to 4 writable `f32` elements and `out_renderer_id`
/// points to 16 writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_render_pipeline_event_get_camera(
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
            set_last_error("event camera output pointer is null");
            return StatusCode::InvalidArgument;
        }
        ACTIVE_EVENT_CAMERAS.with(|stack| {
            let stack = stack.borrow();
            let Some(top) = stack.last() else {
                set_last_error("no active render pipeline event callback on this thread");
                return StatusCode::NotReady;
            };
            let Some(camera) = top.as_ref() else {
                set_last_error("active render pipeline event has no camera");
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
    })
}
