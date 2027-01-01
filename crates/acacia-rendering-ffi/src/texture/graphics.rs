use acacia_ffi_abi::{In, required};
use acacia_gpu::runtime_render_texture::RuntimeRenderTextureEntry;
use acacia_render::GraphicsError;
use acacia_render::engine::blit_texture_to_runtime_render_texture;
use acacia_rhi::Handle;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::conversions::texture_ref_value;
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::types::FfiTextureRef;

/// Blit any [`FfiTextureRef`] (`Asset`, `RenderAsset`, `Runtime`, `Render`) to
/// an owned destination render texture on the GPU.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_graphics_blit(src: In<'_, FfiTextureRef>, dst: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let ffi_src = match required(src) {
            Ok(&value) => value,
            Err(err) => return report("src", err),
        };
        let source = match texture_ref_value("src", ffi_src) {
            Ok(source) => source,
            Err(status) => return status,
        };
        let Some(dst_handle) = Handle::<RuntimeRenderTextureEntry>::from_bits(dst) else {
            set_last_error("invalid destination render texture handle");
            return StatusCode::InvalidArgument;
        };
        match with_world_mut(|world| blit_texture_to_runtime_render_texture(world, source, dst_handle)) {
            Some(Ok(())) => StatusCode::Ok,
            Some(Err(err)) => {
                set_last_error(&err.to_string());
                map_blit_error(err)
            }
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

fn map_blit_error(error: GraphicsError) -> StatusCode {
    match error {
        GraphicsError::NilBlitSource
        | GraphicsError::SameBlitTarget
        | GraphicsError::StaleBlitSource
        | GraphicsError::StaleBlitDestination
        | GraphicsError::UnsupportedBlitTexture
        | GraphicsError::InvalidRenderScale { .. }
        | GraphicsError::InvalidBrightness { .. }
        | GraphicsError::UnknownQualityLevel { .. } => StatusCode::InvalidArgument,
        GraphicsError::BlitAssetNotLoaded | GraphicsError::RenderersNotAssembled => StatusCode::NotReady,
        GraphicsError::MissingResource(_) | GraphicsError::GpuUnavailable => StatusCode::InternalError,
        _ => StatusCode::InternalError,
    }
}

#[cfg(test)]
#[path = "../tests/texture/graphics.rs"]
mod tests;
