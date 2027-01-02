use acacia_ffi_abi::{ArgError, Out};
use acacia_gpu::runtime_render_texture::{RuntimeRenderTextureEntry, RuntimeRenderTextureRegistry};
use acacia_gpu::{FinalizeOutcome, RuntimeRenderTextureError};
use acacia_rhi::Handle;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::report;

use crate::gpu_resources::{GpuResourcesMask, RemovedGpuResources};
use crate::rendering_error::{rendering_call, status_of};

const MISSING_TEXTURES: RuntimeRenderTextureError =
    RuntimeRenderTextureError::MissingResource("RuntimeRenderTextureRegistry");

/// Create a new RuntimeRenderTexture.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_runtime_render_texture_create(
    width: u32,
    height: u32,
    format: u8,
    out_handle: Out<'_, u64>,
) -> StatusCode {
    rendering_call(|| {
        if out_handle.is_null() {
            return report("out_handle", ArgError::Null { len: None });
        }
        let Some(format) = acacia_gpu::engine::texture_format_from_u8(format) else {
            set_last_error("invalid render texture format");
            return StatusCode::InvalidArgument;
        };
        status_of::<RuntimeRenderTextureError>(with_world_mut(|world| {
            let mut gpu_resources =
                RemovedGpuResources::take(world, GpuResourcesMask::new().with_textures(true).with_gpu(true));
            let world = &mut *gpu_resources.world;
            let mut reg = world
                .get_resource_mut::<RuntimeRenderTextureRegistry>()
                .ok_or(MISSING_TEXTURES)?;
            let created = match (gpu_resources.gpu.as_ref(), gpu_resources.textures.as_mut()) {
                (Some(gpu), Some(textures)) => reg.create_with_gpu(width, height, format, gpu, textures),
                _ => reg.create_checked(width, height, format, 1),
            };
            out_handle.write(created?.value());
            Ok(())
        }))
    })
}

/// Destroy a RuntimeRenderTexture at the next `TextureRelease`, keeping it alive for
/// any queued readback submitted earlier in the same frame. When called on a
/// thread with no bound world (such as the CLR finalizer thread), queues the
/// handle on its owning registry's `DroppedHandles`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_runtime_render_texture_destroy(handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        match with_world(|world| {
            let reg = world.resource::<RuntimeRenderTextureRegistry>();
            let h: Handle<RuntimeRenderTextureEntry> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            if reg.get(h).is_some() {
                reg.dropped_handles().push(h);
                StatusCode::Ok
            } else {
                set_last_error("invalid render texture handle");
                StatusCode::InvalidArgument
            }
        }) {
            Some(status) => status,
            None => match Handle::from_bits(handle)
                .map(RuntimeRenderTextureRegistry::queue_finalized)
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

/// Get the width of a RuntimeRenderTexture.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_runtime_render_texture_get_width(handle: u64, out: Out<'_, u32>) -> StatusCode {
    read_entry(handle, out, |texture| texture.width)
}

/// Get the height of a RuntimeRenderTexture.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_runtime_render_texture_get_height(handle: u64, out: Out<'_, u32>) -> StatusCode {
    read_entry(handle, out, |texture| texture.height)
}

/// Write what `read` takes from the render texture `handle` names into `out`.
fn read_entry(handle: u64, out: Out<'_, u32>, read: impl FnOnce(&RuntimeRenderTextureEntry) -> u32) -> StatusCode {
    rendering_call(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        status_of::<RuntimeRenderTextureError>(with_world(|world| {
            let reg = world
                .get_resource::<RuntimeRenderTextureRegistry>()
                .ok_or(MISSING_TEXTURES)?;
            let texture = reg
                .get(super::live_handle(handle))
                .ok_or(RuntimeRenderTextureError::InvalidHandle)?;
            out.write(read(texture));
            Ok(())
        }))
    })
}
