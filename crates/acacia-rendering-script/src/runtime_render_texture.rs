use acacia_core::TextureRef;
use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_gpu::{
    DroppedHandles, RuntimeRenderTextureEntry, RuntimeRenderTextureError, RuntimeRenderTextureRegistry, TextureFormat,
};
use acacia_rhi::Handle;
use acacia_script_host::access::{CallAccess, layout_claim};
use acacia_script_host::ctx::ScriptCtx;
use acacia_script_host::registry::records::{CLAIM_AXIS_RESOURCE_WRITE, LayoutClaim};

/// Description of an offscreen render texture, the twin of C#
/// `RenderTextureDescriptor`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct RenderTextureDescriptor {
    pub width: u32,
    pub height: u32,
    pub format: TextureFormat,
}

impl RenderTextureDescriptor {
    /// A render texture of `width` by `height` pixels of `format`.
    pub const fn new(width: u32, height: u32, format: TextureFormat) -> Self {
        Self { width, height, format }
    }

    /// Whether `format` is a floating-point HDR color format.
    pub const fn is_hdr(self) -> bool {
        matches!(
            self.format,
            TextureFormat::Rgba16Float | TextureFormat::Rgba32Float | TextureFormat::Rg11B10Ufloat
        )
    }

    /// An HDR render texture descriptor using [`TextureFormat::Rgba16Float`].
    pub const fn hdr(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            format: TextureFormat::Rgba16Float,
        }
    }

    /// An LDR render texture descriptor using [`TextureFormat::Rgba8UnormSrgb`].
    pub const fn ldr(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            format: TextureFormat::Rgba8UnormSrgb,
        }
    }
}

/// An offscreen render target texture owned by a Rust script, the twin of C#
/// `RuntimeRenderTexture`.
///
/// It lives in the world's `RuntimeRenderTextureRegistry`, reached by name through
/// the script context, so it works the same from the host and from a plugin
/// image. Dropping it pushes its handle onto the registry's dropped list, and
/// `GpuPlugin` destroys the entry in `PostRender`.
///
/// Its size, format and sample count never change after creation. A
/// declared-access script declares `call_write(RuntimeRenderTexture)` to create
/// render textures.
pub struct RuntimeRenderTexture {
    handle: Handle<RuntimeRenderTextureEntry>,
    width: u32,
    height: u32,
    format: TextureFormat,
    sample_count: u32,
    dropped: DroppedHandles<RuntimeRenderTextureEntry>,
}

impl CallAccess for RuntimeRenderTexture {
    const READ: &'static [LayoutClaim] = &[];
    const WRITE: &'static [LayoutClaim] = &[layout_claim::<RuntimeRenderTextureRegistry>(
        "RuntimeRenderTextureRegistry",
        CLAIM_AXIS_RESOURCE_WRITE,
    )];
}

impl RuntimeRenderTexture {
    /// Create a render texture described by `descriptor`.
    pub fn new(
        ctx: &mut ScriptCtx<'_>,
        descriptor: RenderTextureDescriptor,
    ) -> Result<Self, RuntimeRenderTextureError> {
        let mut registry =
            ctx.resource_mut::<RuntimeRenderTextureRegistry>()
                .ok_or(RuntimeRenderTextureError::MissingResource(
                    "RuntimeRenderTextureRegistry",
                ))?;
        let sample_count = 1;
        let handle = registry.create_checked(descriptor.width, descriptor.height, descriptor.format, sample_count)?;
        Ok(Self {
            handle,
            width: descriptor.width,
            height: descriptor.height,
            format: descriptor.format,
            sample_count,
            dropped: registry.dropped_handles(),
        })
    }

    /// Create an HDR render texture using [`TextureFormat::Rgba16Float`].
    pub fn create_hdr(ctx: &mut ScriptCtx<'_>, width: u32, height: u32) -> Result<Self, RuntimeRenderTextureError> {
        Self::new(ctx, RenderTextureDescriptor::hdr(width, height))
    }

    /// Create an LDR render texture using [`TextureFormat::Rgba8UnormSrgb`].
    pub fn create_ldr(ctx: &mut ScriptCtx<'_>, width: u32, height: u32) -> Result<Self, RuntimeRenderTextureError> {
        Self::new(ctx, RenderTextureDescriptor::ldr(width, height))
    }

    /// Width of the render texture in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Height of the render texture in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Color format requested for this render texture.
    pub fn format(&self) -> TextureFormat {
        self.format
    }

    /// Whether this render texture uses a floating-point HDR color format.
    pub fn is_hdr(&self) -> bool {
        RenderTextureDescriptor {
            width: self.width,
            height: self.height,
            format: self.format,
        }
        .is_hdr()
    }

    pub(crate) fn handle(&self) -> Handle<RuntimeRenderTextureEntry> {
        self.handle
    }

    pub(crate) fn sample_count(&self) -> u32 {
        self.sample_count
    }
}

impl From<&RuntimeRenderTexture> for TextureRef {
    fn from(texture: &RuntimeRenderTexture) -> Self {
        texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(texture.handle.value()))
    }
}

impl Drop for RuntimeRenderTexture {
    fn drop(&mut self) {
        self.dropped.push(self.handle);
    }
}

#[cfg(test)]
#[path = "tests/runtime_render_texture.rs"]
mod tests;
