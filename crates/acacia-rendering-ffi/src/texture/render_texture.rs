use acacia_gpu::render_texture::{RenderTexture, RenderTextureFormat, RenderTextureRegistry};
use acacia_rhi::Handle;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{ArgError, Out};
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
    acacia_scripting_core::abi::guard(|| {
        if out_handle.is_null() {
            return report("out_handle", ArgError::Null { len: None });
        }
        let fmt = match RenderTextureFormat::from_u8(format) {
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
            let reg = world.resource_mut::<RenderTextureRegistry>();
            let created = if let (Some(gpu), Some(texture_store)) =
                (gpu_resources.gpu.as_ref(), gpu_resources.textures.as_mut())
            {
                reg.create_with_gpu(width, height, fmt, gpu, texture_store)
            } else {
                reg.create(width, height, fmt)
            };
            match created {
                Some(handle) => {
                    out_handle.write(handle.to_bits());
                    StatusCode::Ok
                }
                None => {
                    set_last_error("width and height must be non-zero");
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

/// Destroy a RenderTexture.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_render_texture_destroy(handle: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        match with_world_mut(|world| {
            let mut gpu_resources = RemovedGpuResources::take(world, GpuResourcesMask::new().with_textures(true));
            let world = &mut *gpu_resources.world;
            let reg = world.resource_mut::<RenderTextureRegistry>();
            let h: Handle<RenderTexture> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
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
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Get the width of a RenderTexture.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_render_texture_get_width(handle: u64, out: Out<'_, u32>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match with_world(|world| {
            let reg = world.resource::<RenderTextureRegistry>();
            let h: Handle<RenderTexture> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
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
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match with_world(|world| {
            let reg = world.resource::<RenderTextureRegistry>();
            let h: Handle<RenderTexture> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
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
