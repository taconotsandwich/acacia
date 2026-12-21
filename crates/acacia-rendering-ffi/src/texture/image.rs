//! Encoded image bytes a script holds, decoded into a new runtime Texture2D.
//!
//! A runtime texture's size is fixed when it is created, so decoding makes a
//! new texture of the image's size rather than refilling an existing one.

use super::lifecycle::{apply, destroy};
use acacia_ecs::World;
use acacia_ffi_abi::{ArgError, Out, slice};
use acacia_gpu::runtime_texture::{RuntimeTexture, RuntimeTextureRegistry};
use acacia_gpu::{GpuDevice, TextureFormat};
use acacia_image::{ImageDecodeError, Texture, decode_image};
use acacia_rhi::Handle;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::report;

/// Decode `len` bytes of an encoded image (PNG, JPEG, BMP, GIF, an RGBA8
/// ATEX texture, ...) into a new runtime Texture2D of its size, Rgba8UnormSrgb
/// when `srgb` is non-zero and Rgba8Unorm otherwise, uploaded to the GPU as
/// [`acacia_runtime_texture_apply`](super::acacia_runtime_texture_apply) would.
///
/// Bytes that decode to no image are an `InvalidArgument`; a build without
/// runtime image codecs answers `Unsupported` for anything but ATEX.
///
/// # Safety
///
/// `data` points to `len` readable bytes, or `len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_runtime_texture_create_from_image(
    data: *const u8,
    len: i32,
    srgb: u8,
    out_handle: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_handle.is_null() {
            return report("out_handle", ArgError::Null { len: None });
        }
        // SAFETY: C# passes `data` as `len` readable bytes.
        let data = match unsafe { slice(data, len) } {
            Ok(data) => data,
            Err(err) => return report("data", err),
        };
        let image = match decode_image(data) {
            Ok(image) => image,
            Err(error @ ImageDecodeError::NoCodecs) => {
                set_last_error(&format!("data: {error}"));
                return StatusCode::Unsupported;
            }
            Err(error @ ImageDecodeError::Invalid(_)) => {
                set_last_error(&format!("data: {error}"));
                return StatusCode::InvalidArgument;
            }
        };
        let format = if srgb != 0 {
            TextureFormat::Rgba8UnormSrgb
        } else {
            TextureFormat::Rgba8Unorm
        };

        match with_world_mut(|world| create(world, &image, format)) {
            Some(Ok(handle)) => {
                out_handle.write(handle.value());
                StatusCode::Ok
            }
            Some(Err(status)) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// A runtime texture holding `image`'s pixels, uploaded when the world has a
/// GPU. Nothing is left behind when it fails.
fn create(world: &mut World, image: &Texture, format: TextureFormat) -> Result<Handle<RuntimeTexture>, StatusCode> {
    // The GPU refuses a texture past its limit, and creating one panics, so an
    // image that large is refused before it becomes a texture.
    if let Some(gpu) = world.get_resource::<GpuDevice>() {
        let max = gpu.limits().max_texture_dimension_2d;
        if image.width() > max || image.height() > max {
            set_last_error(&format!(
                "data: the image is {}x{}, but this GPU's textures are at most {max} texels on a side",
                image.width(),
                image.height()
            ));
            return Err(StatusCode::InvalidArgument);
        }
    }
    let reg = world.resource_mut::<RuntimeTextureRegistry>();
    let Some(handle) = reg.create(image.width(), image.height(), format) else {
        set_last_error("data: the image has no pixels");
        return Err(StatusCode::InvalidArgument);
    };
    // Both formats hold four bytes a pixel, as a decoded image does.
    let filled = reg.set_pixels(handle, acacia_image::engine::texture_data(image));
    let status = if filled {
        apply(world, handle)
    } else {
        set_last_error("data: the decoded pixels do not fill the texture");
        StatusCode::InternalError
    };
    if status == StatusCode::Ok {
        Ok(handle)
    } else {
        destroy(world, handle);
        Err(status)
    }
}

#[cfg(test)]
#[path = "../tests/texture/image.rs"]
mod tests;
