use acacia_core::TextureRef;
use acacia_core::engine::{TextureRefParts, texture_ref_parts};
use acacia_gpu::{RenderTextureEntry, RenderTextureRegistry, RuntimeTextureEntry, RuntimeTextureRegistry};
use acacia_render::engine::{GraphicsBlitQueue, ImageTexture};
use acacia_render::render_texture_asset::RenderTextureAsset;
use acacia_render::{Graphics, GraphicsError};
use acacia_rhi::Handle;
use acacia_script_host::ctx::ScriptCtx;

use crate::RenderTexture;
use crate::engine::render_texture_handle;

/// Script-facing GPU blit method for [`Graphics`], matching C# `Graphics.Blit`.
pub trait GraphicsScriptExt: crate::engine::Sealed {
    /// Queue a GPU blit of `source` into `dest`, run in call order by the host
    /// in `Phase::PreRender` before the frame's compute dispatches.
    ///
    /// Uses the same GPU pass as C# `Graphics.Blit`: the source texture's
    /// format governs how its texels are sampled and the destination's format
    /// governs how they are written, so blitting a linear `Rgba8Unorm` source
    /// into an sRGB render texture encodes the linear samples as sRGB and
    /// produces brighter pixels than a raw byte copy.
    ///
    /// Refuses a nil source, a source equal to `dest`, a dead runtime or
    /// render texture handle, or an asset that is not loaded.
    fn blit(ctx: &mut ScriptCtx<'_>, source: TextureRef, dest: &RenderTexture) -> Result<(), GraphicsError>;
}

impl GraphicsScriptExt for Graphics {
    fn blit(ctx: &mut ScriptCtx<'_>, source: TextureRef, dest: &RenderTexture) -> Result<(), GraphicsError> {
        if source.is_nil() {
            return Err(GraphicsError::NilBlitSource);
        }
        let dest_handle = render_texture_handle(dest);
        if matches!(texture_ref_parts(source), TextureRefParts::Render(bits) if bits == dest_handle.value()) {
            return Err(GraphicsError::SameBlitTarget);
        }

        {
            let render_textures = ctx
                .resource::<RenderTextureRegistry>()
                .ok_or(GraphicsError::MissingResource("RenderTextureRegistry"))?;
            if render_textures.get(dest_handle).is_none() {
                return Err(GraphicsError::StaleBlitDestination);
            }
            if let TextureRefParts::Render(bits) = texture_ref_parts(source) {
                let src_handle = Handle::<RenderTextureEntry>::from_bits(bits).ok_or(GraphicsError::StaleBlitSource)?;
                if render_textures.get(src_handle).is_none() {
                    return Err(GraphicsError::StaleBlitSource);
                }
            }
        }

        match texture_ref_parts(source) {
            TextureRefParts::Nil => return Err(GraphicsError::NilBlitSource),
            TextureRefParts::Render(_) => {}
            TextureRefParts::Runtime(bits) => {
                let runtime_textures = ctx
                    .resource::<RuntimeTextureRegistry>()
                    .ok_or(GraphicsError::MissingResource("RuntimeTextureRegistry"))?;
                let src_handle =
                    Handle::<RuntimeTextureEntry>::from_bits(bits).ok_or(GraphicsError::StaleBlitSource)?;
                if runtime_textures.get(src_handle).is_none() {
                    return Err(GraphicsError::StaleBlitSource);
                }
            }
            TextureRefParts::Asset(id) => {
                let Ok(handle) = ctx.load_asset_by_id::<ImageTexture>(id) else {
                    return Err(GraphicsError::BlitAssetNotLoaded);
                };
                if !handle.is_loaded() {
                    return Err(GraphicsError::BlitAssetNotLoaded);
                }
            }
            TextureRefParts::RenderAsset(id) => {
                let Ok(handle) = ctx.load_asset_by_id::<RenderTextureAsset>(id) else {
                    return Err(GraphicsError::BlitAssetNotLoaded);
                };
                if !handle.is_loaded() {
                    return Err(GraphicsError::BlitAssetNotLoaded);
                }
            }
        }

        let mut queue = ctx
            .resource_mut::<GraphicsBlitQueue>()
            .ok_or(GraphicsError::MissingResource("GraphicsBlitQueue"))?;
        queue.enqueue(source, dest_handle);
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/graphics_ext.rs"]
mod tests;
