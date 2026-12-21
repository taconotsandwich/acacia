use std::cell::{Cell, RefCell};
use std::ptr::NonNull;

use acacia_core::Entity;
use acacia_render::engine::{begin_frame_script_graph, finish_frame_script_graph};
use acacia_render::{AcaciaRenderPipelineFrame, frame_render_camera_by_address};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;

use super::features::parse_kind;
use super::render_graph::{
    abort_owned_render_graph, clear_last_graph_error, push_owned_render_graph, record_graph_error,
    take_owned_render_graph,
};

struct ActiveFrameEntry {
    frame: NonNull<AcaciaRenderPipelineFrame<'static>>,
    serial: u64,
    borrowed: bool,
}

thread_local! {
    static ACTIVE_FRAMES: RefCell<Vec<ActiveFrameEntry>> = const { RefCell::new(Vec::new()) };
    static NEXT_FRAME_SERIAL: Cell<u64> = const { Cell::new(0) };
}

struct FrameScopeGuard {
    depth: usize,
    serial: u64,
}

impl Drop for FrameScopeGuard {
    fn drop(&mut self) {
        let _ = ACTIVE_FRAMES.try_with(|frames| {
            let mut frames = frames.borrow_mut();
            debug_assert!(
                frames.len() == self.depth + 1 && frames[self.depth].serial == self.serial,
                "active render pipeline frame popped out of order"
            );
            frames.truncate(self.depth);
        });
    }
}

struct FrameLendGuard {
    depth: usize,
    serial: u64,
    frame: NonNull<AcaciaRenderPipelineFrame<'static>>,
}

impl Drop for FrameLendGuard {
    fn drop(&mut self) {
        let _ = ACTIVE_FRAMES.try_with(|frames| {
            let mut frames = frames.borrow_mut();
            if let Some(entry) = frames.get_mut(self.depth).filter(|entry| entry.serial == self.serial) {
                entry.borrowed = false;
            }
        });
    }
}

/// Bind `frame` as the active render pipeline frame on this thread for the
/// duration of `f` so C ABI frame exports can drive it safely.
///
/// The guard pops on return and on unwind, and re-entrant exclusive borrows
/// are rejected with `StatusCode::NotReady`.
pub fn enter_render_pipeline_frame<R>(frame: &mut AcaciaRenderPipelineFrame<'_>, f: impl FnOnce() -> R) -> R {
    let serial = NEXT_FRAME_SERIAL.with(|next| {
        let value = next.get();
        next.set(value.wrapping_add(1));
        value
    });
    // SAFETY: The erased `'static` lifetime is strictly bounded by `_guard`,
    // which removes the entry before `frame` can be touched again by the caller.
    let ptr = NonNull::from(frame).cast::<AcaciaRenderPipelineFrame<'static>>();
    let depth = ACTIVE_FRAMES.with(|frames| {
        let mut frames = frames.borrow_mut();
        frames.push(ActiveFrameEntry {
            frame: ptr,
            serial,
            borrowed: false,
        });
        frames.len() - 1
    });
    let _guard = FrameScopeGuard { depth, serial };
    f()
}

fn with_active_frame_mut<R>(f: impl FnOnce(&mut AcaciaRenderPipelineFrame<'_>) -> R) -> Option<R> {
    let lend = ACTIVE_FRAMES.with(|frames| {
        let mut frames = frames.borrow_mut();
        let depth = frames.len().checked_sub(1)?;
        let entry = &mut frames[depth];
        if entry.borrowed {
            return None;
        }
        entry.borrowed = true;
        Some(FrameLendGuard {
            depth,
            serial: entry.serial,
            frame: entry.frame,
        })
    })?;
    // SAFETY: `lend.frame` was pushed by a live `enter_render_pipeline_frame`
    // call higher on this thread's stack, and `entry.borrowed = true` guarantees
    // exclusive access until `lend` drops.
    let frame = unsafe { &mut *lend.frame.as_ptr() };
    Some(f(frame))
}

/// Render every planned camera of the active [`AcaciaRenderPipelineFrame`] in
/// default priority order.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_render_pipeline_frame_render_cameras() -> StatusCode {
    acacia_ffi_abi::guard(|| {
        with_active_frame_mut(|frame| {
            frame.render_cameras();
            StatusCode::Ok
        })
        .unwrap_or_else(|| {
            set_last_error("no active render pipeline frame on this thread");
            StatusCode::NotReady
        })
    })
}

/// Render one camera of the active [`AcaciaRenderPipelineFrame`].
///
/// Uses `camera_index` when non-negative; otherwise matches by `camera_entity`
/// (0 meaning no entity) and optional `kind` (`has_kind` 1 or 0).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_render_pipeline_frame_render_camera(
    camera_index: i32,
    camera_entity: u64,
    has_kind: u8,
    kind: u32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let parsed_kind = match has_kind {
            0 => None,
            1 => match parse_kind(kind) {
                Ok(kind) => Some(kind),
                Err(status) => return status,
            },
            _ => {
                set_last_error("has_kind must be 0 or 1");
                return StatusCode::InvalidArgument;
            }
        };
        let index = if camera_index >= 0 {
            Some(camera_index as usize)
        } else {
            None
        };
        let entity = if camera_entity == 0 {
            None
        } else {
            Some(Entity::new(camera_entity as u32, (camera_entity >> 32) as u32))
        };

        with_active_frame_mut(
            |frame| match frame_render_camera_by_address(frame, index, entity, parsed_kind) {
                Some(true) => StatusCode::Ok,
                Some(false) => {
                    set_last_error("camera output failed to render");
                    StatusCode::InternalError
                }
                None => {
                    set_last_error("camera is not part of the active render pipeline frame");
                    StatusCode::ReferenceNotFound
                }
            },
        )
        .unwrap_or_else(|| {
            set_last_error("no active render pipeline frame on this thread");
            StatusCode::NotReady
        })
    })
}

/// Begin a scoped frame-level [`acacia_render::RenderGraph`] on the active
/// [`AcaciaRenderPipelineFrame`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_render_pipeline_frame_begin_graph() -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        with_active_frame_mut(|frame| {
            let (graph, ctx_desc) = begin_frame_script_graph(frame);
            push_owned_render_graph(graph, ctx_desc);
            StatusCode::Ok
        })
        .unwrap_or_else(|| {
            set_last_error("no active render pipeline frame on this thread");
            StatusCode::NotReady
        })
    })
}

/// Execute the scoped frame-level [`acacia_render::RenderGraph`] natively on
/// the active [`AcaciaRenderPipelineFrame`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_render_pipeline_frame_execute_graph() -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        let graph = match take_owned_render_graph() {
            Ok(graph) => graph,
            Err(status) => return status,
        };
        with_active_frame_mut(|frame| match finish_frame_script_graph(frame, graph) {
            Ok(()) => StatusCode::Ok,
            Err(error) => record_graph_error(error),
        })
        .unwrap_or_else(|| {
            set_last_error("no active render pipeline frame on this thread");
            StatusCode::NotReady
        })
    })
}

/// Abort and discard an uncommitted frame-level [`acacia_render::RenderGraph`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_render_pipeline_frame_abort_graph() {
    acacia_ffi_abi::guard(abort_owned_render_graph);
}

#[cfg(test)]
#[path = "../tests/render_pipeline/frame.rs"]
mod tests;
