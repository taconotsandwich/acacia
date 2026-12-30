use crate::gpu_resources::{GpuResourcesMask, RemovedGpuResources};
use acacia_ecs::World;
use acacia_ffi_abi::{ArgError, Out};
use acacia_gpu::FinalizeOutcome;
use acacia_gpu::runtime_texture::{RuntimeTextureEntry, RuntimeTextureRegistry};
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
    acacia_ffi_abi::guard(|| {
        if out_handle.is_null() {
            return report("out_handle", ArgError::Null { len: None });
        }
        let Some(fmt) = acacia_gpu::engine::texture_format_from_u8(format) else {
            set_last_error("invalid texture format");
            return StatusCode::InvalidArgument;
        };

        match with_world_mut(|world| {
            let limits = super::texture_limits(world);
            let mut reg = world.resource_mut::<RuntimeTextureRegistry>();
            match reg.create(width, height, fmt, &limits) {
                Ok(handle) => {
                    out_handle.write(handle.value());
                    StatusCode::Ok
                }
                Err(error) => {
                    set_last_error(&error.to_string());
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
pub extern "C" fn acacia_runtime_texture_apply(handle: u64, _update_mipmaps: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        match with_world_mut(|world| apply(world, Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER))) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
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
pub(super) fn apply(world: &mut World, handle: Handle<RuntimeTextureEntry>) -> StatusCode {
    let mut gpu_resources =
        RemovedGpuResources::take(world, GpuResourcesMask::new().with_textures(true).with_gpu(true));
    let world = &mut *gpu_resources.world;
    let mut reg = world.resource_mut::<RuntimeTextureRegistry>();
    if let (Some(gpu), Some(texture_store)) = (gpu_resources.gpu.as_ref(), gpu_resources.textures.as_mut()) {
        if reg.ensure_gpu_texture(handle, gpu, texture_store).is_some() {
            StatusCode::Ok
        } else {
            set_last_error("invalid texture handle or GPU upload failed");
            StatusCode::InvalidArgument
        }
    } else {
        match reg.get_mut(handle) {
            Some(tex) => {
                acacia_gpu::engine::RuntimeTextureState::of_mut(tex).gpu_dirty = true;
                StatusCode::Ok
            }
            None => {
                set_last_error("invalid texture handle");
                StatusCode::InvalidArgument
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/texture/lifecycle.rs"]
mod tests;
