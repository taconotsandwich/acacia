use acacia_core::engine::{TextureRefParts, texture_ref_parts};
use acacia_core::{AssetRef, TextureRef};
use acacia_gpu::{
    GpuDevice, RuntimeRenderTextureEntry, RuntimeRenderTextureRegistry, RuntimeTextureEntry, RuntimeTextureRegistry,
};
use acacia_render::engine::{
    GraphicsBlitQueue, ImageTexture, graphics_device_limits_from_rhi, msaa_sample_count_from_u32,
};
use acacia_render::render_texture_asset::RenderTexture;
use acacia_render::{
    CameraRenderers, Graphics, GraphicsDeviceLimits, GraphicsError, MsaaSampleCount, RenderConfigError,
    RenderTargetSettings,
};
use acacia_rhi::Handle;
use acacia_script_host::ctx::{Assets, ScriptCtx};

use crate::RuntimeRenderTexture;
use crate::engine::runtime_render_texture_handle;

/// Script-facing GPU blit, quality-level, active MSAA sample count, and device
/// limit queries for [`Graphics`], matching C# `Graphics.Blit`,
/// `Graphics.QualityLevel`, `Graphics.ActiveMsaaSampleCount`, and
/// `Graphics.DeviceLimits`.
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
    fn blit(ctx: &mut ScriptCtx<'_>, source: TextureRef, dest: &RuntimeRenderTexture) -> Result<(), GraphicsError>;

    /// The index of the render pipeline quality level set for the cameras, or
    /// `None` while automatic selection picks the highest level the device's
    /// capabilities meet (or when the renderers are not assembled).
    fn quality_level(ctx: &ScriptCtx<'_>) -> Option<usize>;

    /// Draw at quality `level`, an index into the project's quality levels, or
    /// at the one automatic selection picks for `None`, from the start of the
    /// next frame. Refuses an unknown level or unassembled camera renderers.
    fn set_quality_level(ctx: &mut ScriptCtx<'_>, level: Option<usize>) -> Result<(), GraphicsError>;

    /// The multisample count the cameras actually draw with (after the engine
    /// lowers any count the active device lacks for the render target formats),
    /// or `None` when no render target settings exist in the world.
    fn active_msaa_sample_count(ctx: &ScriptCtx<'_>) -> Option<MsaaSampleCount>;

    /// The curated GPU resource and compute dispatch limits reported by the
    /// active graphics device, or `None` when no device exists in the world.
    fn device_limits(ctx: &ScriptCtx<'_>) -> Option<GraphicsDeviceLimits>;
}

impl GraphicsScriptExt for Graphics {
    fn blit(ctx: &mut ScriptCtx<'_>, source: TextureRef, dest: &RuntimeRenderTexture) -> Result<(), GraphicsError> {
        if source.is_nil() {
            return Err(GraphicsError::NilBlitSource);
        }
        let dest_handle = runtime_render_texture_handle(dest);
        let dest_bits = dest_handle.value();
        if matches!(texture_ref_parts(source), TextureRefParts::RuntimeRenderTexture(bits) if bits == dest_bits) {
            return Err(GraphicsError::SameBlitTarget);
        }

        {
            let runtime_render_textures = ctx
                .resource::<RuntimeRenderTextureRegistry>()
                .ok_or(GraphicsError::MissingResource("RuntimeRenderTextureRegistry"))?;
            if runtime_render_textures.get(dest_handle).is_none() {
                return Err(GraphicsError::StaleBlitDestination);
            }
            if let TextureRefParts::RuntimeRenderTexture(bits) = texture_ref_parts(source) {
                let src_handle =
                    Handle::<RuntimeRenderTextureEntry>::from_bits(bits).ok_or(GraphicsError::StaleBlitSource)?;
                if runtime_render_textures.get(src_handle).is_none() {
                    return Err(GraphicsError::StaleBlitSource);
                }
            }
        }

        match texture_ref_parts(source) {
            TextureRefParts::Nil => return Err(GraphicsError::NilBlitSource),
            TextureRefParts::RuntimeRenderTexture(_) => {}
            TextureRefParts::RuntimeTexture(bits) => {
                let runtime_textures = ctx
                    .resource::<RuntimeTextureRegistry>()
                    .ok_or(GraphicsError::MissingResource("RuntimeTextureRegistry"))?;
                let src_handle =
                    Handle::<RuntimeTextureEntry>::from_bits(bits).ok_or(GraphicsError::StaleBlitSource)?;
                if runtime_textures.get(src_handle).is_none() {
                    return Err(GraphicsError::StaleBlitSource);
                }
            }
            TextureRefParts::Texture(id) => {
                if !matches!(Assets::get_loaded::<ImageTexture>(ctx, AssetRef::new(id)), Ok(Some(_))) {
                    return Err(GraphicsError::BlitAssetNotLoaded);
                }
            }
            TextureRefParts::RenderTexture(id) => {
                if !matches!(Assets::get_loaded::<RenderTexture>(ctx, AssetRef::new(id)), Ok(Some(_))) {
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

    fn quality_level(ctx: &ScriptCtx<'_>) -> Option<usize> {
        ctx.resource::<CameraRenderers>()
            .and_then(|renderers| renderers.quality_level())
    }

    fn set_quality_level(ctx: &mut ScriptCtx<'_>, level: Option<usize>) -> Result<(), GraphicsError> {
        let mut renderers = ctx
            .resource_mut::<CameraRenderers>()
            .ok_or(GraphicsError::RenderersNotAssembled)?;
        renderers.set_quality_level(level).map_err(|error| match error {
            RenderConfigError::UnknownQualityLevel { level, count } => {
                GraphicsError::UnknownQualityLevel { level, count }
            }
            _ => GraphicsError::RenderersNotAssembled,
        })
    }

    fn active_msaa_sample_count(ctx: &ScriptCtx<'_>) -> Option<MsaaSampleCount> {
        ctx.resource::<RenderTargetSettings>()
            .and_then(|settings| msaa_sample_count_from_u32(settings.sample_count))
    }

    fn device_limits(ctx: &ScriptCtx<'_>) -> Option<GraphicsDeviceLimits> {
        ctx.resource::<GpuDevice>()
            .map(|gpu| graphics_device_limits_from_rhi(gpu.limits()))
    }
}

#[cfg(test)]
#[path = "tests/graphics_ext.rs"]
mod tests;
