use acacia_ffi_abi::{ArgError, Out};
use acacia_gpu::FinalizeOutcome;
use acacia_gpu::render_texture::{RenderTextureEntry, RenderTextureRegistry};
use acacia_rhi::{GraphicsLimits, Handle};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::report;

use crate::gpu_resources::{GpuResourcesMask, RemovedGpuResources};

/// Create a new RenderTexture.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_render_texture_create(
    width: u32,
    height: u32,
    format: u8,
    out_handle: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_handle.is_null() {
            return report("out_handle", ArgError::Null { len: None });
        }
        let fmt = match acacia_gpu::engine::texture_format_from_u8(format).filter(|f| f.supports_render_texture()) {
            Some(f) => f,
            None => {
                set_last_error("invalid render texture format");
                return StatusCode::InvalidArgument;
            }
        };

        match with_world_mut(|world| {
            let mut gpu_resources =
                RemovedGpuResources::take(world, GpuResourcesMask::new().with_textures(true).with_gpu(true));
            let world = &mut *gpu_resources.world;
            let mut reg = world.resource_mut::<RenderTextureRegistry>();
            let (created, limit) = if let (Some(gpu), Some(texture_store)) =
                (gpu_resources.gpu.as_ref(), gpu_resources.textures.as_mut())
            {
                let limit = gpu.limits().max_texture_dimension_2d;
                (reg.create_with_gpu(width, height, fmt, gpu, texture_store), limit)
            } else {
                let limit = GraphicsLimits::default().max_texture_dimension_2d;
                (reg.create(width, height, fmt), limit)
            };
            match created {
                Some(handle) => {
                    out_handle.write(handle.value());
                    StatusCode::Ok
                }
                None => {
                    set_last_error(&format!(
                        "width and height must be non-zero and at most {limit} texels, not {width}x{height}"
                    ));
                    StatusCode::InvalidArgument
                }
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Destroy a RenderTexture. When called on a thread with no bound world
/// (such as the CLR finalizer thread), queues the handle on its owning
/// registry's `DroppedHandles` for destruction on the next `TextureRelease`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_render_texture_destroy(handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        match with_world_mut(|world| {
            let mut gpu_resources = RemovedGpuResources::take(world, GpuResourcesMask::new().with_textures(true));
            let world = &mut *gpu_resources.world;
            let mut reg = world.resource_mut::<RenderTextureRegistry>();
            let h: Handle<RenderTextureEntry> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            let destroyed = if let Some(texture_store) = gpu_resources.textures.as_mut() {
                reg.destroy_with_gpu_textures(h, texture_store)
            } else {
                reg.destroy(h)
            };
            if destroyed {
                StatusCode::Ok
            } else {
                set_last_error("invalid render texture handle");
                StatusCode::InvalidArgument
            }
        }) {
            Some(status) => status,
            None => match Handle::from_bits(handle)
                .map(RenderTextureRegistry::queue_finalized)
                .unwrap_or(FinalizeOutcome::Unknown)
            {
                FinalizeOutcome::Queued | FinalizeOutcome::WorldDropped => StatusCode::Ok,
                FinalizeOutcome::Unknown => {
                    set_last_error("no world pointer set");
                    StatusCode::InternalError
                }
            },
        }
    })
}

/// Get the width of a RenderTexture.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_render_texture_get_width(handle: u64, out: Out<'_, u32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match with_world(|world| {
            let reg = world.resource::<RenderTextureRegistry>();
            let h: Handle<RenderTextureEntry> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            match reg.get(h) {
                Some(rt) => {
                    out.write(rt.width);
                    StatusCode::Ok
                }
                None => {
                    set_last_error("invalid render texture handle");
                    StatusCode::InvalidArgument
                }
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Get the height of a RenderTexture.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_render_texture_get_height(handle: u64, out: Out<'_, u32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match with_world(|world| {
            let reg = world.resource::<RenderTextureRegistry>();
            let h: Handle<RenderTextureEntry> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            match reg.get(h) {
                Some(rt) => {
                    out.write(rt.height);
                    StatusCode::Ok
                }
                None => {
                    set_last_error("invalid render texture handle");
                    StatusCode::InvalidArgument
                }
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}
