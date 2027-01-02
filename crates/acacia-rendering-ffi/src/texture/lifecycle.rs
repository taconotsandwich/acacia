use crate::gpu_resources::{GpuResourcesMask, RemovedGpuResources};
use crate::rendering_error::{rendering_call, status_of};
use acacia_ecs::World;
use acacia_ffi_abi::{ArgError, Out};
use acacia_gpu::runtime_texture::{RuntimeTextureEntry, RuntimeTextureRegistry};
use acacia_gpu::{FinalizeOutcome, RuntimeTextureError};
use acacia_rhi::Handle;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::report;

/// Create a new runtime Texture2D.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_runtime_texture_create(
    width: u32,
    height: u32,
    format: u8,
    out_handle: Out<'_, u64>,
) -> StatusCode {
    rendering_call(|| {
        if out_handle.is_null() {
            return report("out_handle", ArgError::Null { len: None });
        }
        let Some(fmt) = acacia_gpu::engine::texture_format_from_u8(format) else {
            set_last_error("invalid texture format");
            return StatusCode::InvalidArgument;
        };
        status_of(with_world_mut(|world| {
            let limits = super::texture_limits(world);
            let mut reg = world
                .get_resource_mut::<RuntimeTextureRegistry>()
                .ok_or(super::MISSING_TEXTURES)?;
            out_handle.write(reg.create(width, height, fmt, &limits)?.value());
            Ok::<_, RuntimeTextureError>(())
        }))
    })
}

/// Destroy a runtime Texture2D. When called on a thread with no bound world
/// (such as the CLR finalizer thread), queues the handle on its owning
/// registry's `DroppedHandles` for destruction on the next `TextureRelease`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_runtime_texture_destroy(handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        match with_world_mut(|world| {
            if destroy(world, Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER)) {
                StatusCode::Ok
            } else {
                set_last_error("invalid texture handle");
                StatusCode::InvalidArgument
            }
        }) {
            Some(status) => status,
            None => match Handle::from_bits(handle)
                .map(RuntimeTextureRegistry::queue_finalized)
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

/// Upload the texture to the GPU when GPU resources are available.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_runtime_texture_apply(handle: u64) -> StatusCode {
    rendering_call(|| status_of(with_world_mut(|world| apply(world, super::live_handle(handle)))))
}

/// Destroy `handle` and the GPU texture backing it, if any. False when no
/// texture lives under the handle.
pub(super) fn destroy(world: &mut World, handle: Handle<RuntimeTextureEntry>) -> bool {
    let mut gpu_resources = RemovedGpuResources::take(world, GpuResourcesMask::new().with_textures(true));
    let world = &mut *gpu_resources.world;
    let mut reg = world.resource_mut::<RuntimeTextureRegistry>();
    if let Some(texture_store) = gpu_resources.textures.as_mut() {
        reg.destroy_with_gpu_texture(handle, texture_store)
    } else {
        reg.destroy(handle)
    }
}

/// Upload `handle`'s pixels to its GPU texture, creating that texture first,
/// when the world has a GPU; without one, mark the pixels for the upload that
/// follows once it does.
pub(super) fn apply(world: &mut World, handle: Handle<RuntimeTextureEntry>) -> Result<(), RuntimeTextureError> {
    let mut gpu_resources =
        RemovedGpuResources::take(world, GpuResourcesMask::new().with_textures(true).with_gpu(true));
    let world = &mut *gpu_resources.world;
    let mut reg = world
        .get_resource_mut::<RuntimeTextureRegistry>()
        .ok_or(super::MISSING_TEXTURES)?;
    let tex = reg.get_mut(handle).ok_or(RuntimeTextureError::InvalidHandle)?;
    let (width, height) = (tex.width, tex.height);
    let (Some(gpu), Some(texture_store)) = (gpu_resources.gpu.as_ref(), gpu_resources.textures.as_mut()) else {
        acacia_gpu::engine::RuntimeTextureState::of_mut(tex).gpu_dirty = true;
        return Ok(());
    };
    reg.ensure_gpu_texture(handle, gpu, texture_store)
        .map(|_| ())
        .ok_or(RuntimeTextureError::SideOverLimit {
            width,
            height,
            limit: gpu.limits().max_texture_dimension_2d,
        })
}

#[cfg(test)]
#[path = "../tests/texture/lifecycle.rs"]
mod tests;
