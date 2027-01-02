//! Encoded image bytes a script holds, decoded into a new runtime Texture2D.
//!
//! A runtime texture's size is fixed when it is created, so decoding makes a
//! new texture of the image's size rather than refilling an existing one.

use super::lifecycle::{apply, destroy};
use acacia_ecs::World;
use acacia_ffi_abi::{ArgError, Out, slice};
use acacia_gpu::runtime_texture::{RuntimeTextureEntry, RuntimeTextureRegistry};
use acacia_gpu::{RuntimeTextureError, TextureFormat};
use acacia_image::{ImageDecodeError, Texture, decode_image};
use acacia_rhi::Handle;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::report;

use crate::rendering_error::{rendering_call, status_of};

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
    rendering_call(|| {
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

        status_of(with_world_mut(|world| {
            out_handle.write(create(world, &image, format)?.value());
            Ok::<_, RuntimeTextureError>(())
        }))
    })
}

/// A runtime texture holding `image`'s pixels, uploaded when the world has a
/// GPU. Nothing is left behind when it fails.
fn create(
    world: &mut World,
    image: &Texture,
    format: TextureFormat,
) -> Result<Handle<RuntimeTextureEntry>, RuntimeTextureError> {
    let limits = super::texture_limits(world);
    let handle = {
        let mut reg = world
            .get_resource_mut::<RuntimeTextureRegistry>()
            .ok_or(super::MISSING_TEXTURES)?;
        let handle = reg.create(image.width(), image.height(), format, &limits)?;
        reg.set_pixels(handle, acacia_image::engine::texture_data(image))
            .map(|()| handle)
            .map_err(|error| (handle, error))
    };
    handle
        .and_then(|handle| apply(world, handle).map(|()| handle).map_err(|error| (handle, error)))
        .map_err(|(handle, error)| {
            destroy(world, handle);
            error
        })
}

#[cfg(test)]
#[path = "../tests/texture/image.rs"]
mod tests;
