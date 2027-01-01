use acacia_ffi_abi::{In, required};
use acacia_render::engine::blit_texture_to_runtime_render_texture;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::conversions::texture_ref_value;
use acacia_scripting_core::error_buffer::report;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::types::FfiTextureRef;

use crate::rendering_error::{rendering_call, status_of};

/// Blit any [`FfiTextureRef`] (`Asset`, `RenderAsset`, `Runtime`, `Render`) to
/// an owned destination render texture on the GPU.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_graphics_blit(src: In<'_, FfiTextureRef>, dst: u64) -> StatusCode {
    rendering_call(|| {
        let ffi_src = match required(src) {
            Ok(&value) => value,
            Err(err) => return report("src", err),
        };
        let source = match texture_ref_value("src", ffi_src) {
            Ok(source) => source,
            Err(status) => return status,
        };
        status_of(with_world_mut(|world| {
            blit_texture_to_runtime_render_texture(world, source, super::live_handle(dst))
        }))
    })
}

#[cfg(test)]
#[path = "../tests/texture/graphics.rs"]
mod tests;
