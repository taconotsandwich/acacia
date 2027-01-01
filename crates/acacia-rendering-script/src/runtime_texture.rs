use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_core::{Color, TextureRef, TextureWrapMode};
use acacia_gpu::engine::RuntimeTextureState;
use acacia_gpu::{
    DroppedHandles, RuntimeTextureEntry, RuntimeTextureHandle, RuntimeTextureRegistry, TextureFilterMode, TextureFormat,
};
use acacia_script_host::access::{CallAccess, layout_claim};
use acacia_script_host::ctx::ScriptCtx;
use acacia_script_host::registry::records::{CLAIM_AXIS_RESOURCE_READ, CLAIM_AXIS_RESOURCE_WRITE, LayoutClaim};

use crate::RuntimeTextureError;

/// A runtime texture whose pixels a Rust script reads and writes, the twin of
/// C# `RuntimeTexture`.
///
/// It lives in the world's `RuntimeTextureRegistry`, reached by name through
/// the script context, so it works the same from the host and from a plugin
/// image. Dropping it pushes its handle onto the registry's dropped list, and
/// `GpuPlugin` destroys the entry in `PostRender`.
///
/// Its size, format and sample count never change after creation. A
/// declared-access script declares `call_read(RuntimeTexture)` to read pixels
/// and `call_write(RuntimeTexture)` to create textures or change their pixels
/// and sampling state.
pub struct RuntimeTexture {
    handle: RuntimeTextureHandle,
    width: u32,
    height: u32,
    format: TextureFormat,
    sample_count: u32,
    dropped: DroppedHandles<RuntimeTextureEntry>,
}

impl CallAccess for RuntimeTexture {
    const READ: &'static [LayoutClaim] = &[layout_claim::<RuntimeTextureRegistry>(
        "RuntimeTextureRegistry",
        CLAIM_AXIS_RESOURCE_READ,
    )];
    const WRITE: &'static [LayoutClaim] = &[layout_claim::<RuntimeTextureRegistry>(
        "RuntimeTextureRegistry",
        CLAIM_AXIS_RESOURCE_WRITE,
    )];
}

impl RuntimeTexture {
    /// Create a zeroed runtime texture of `width` by `height` texels in
    /// `format`.
    pub fn new(
        ctx: &mut ScriptCtx<'_>,
        width: u32,
        height: u32,
        format: TextureFormat,
    ) -> Result<Self, RuntimeTextureError> {
        let mut registry = ctx
            .resource_mut::<RuntimeTextureRegistry>()
            .ok_or(RuntimeTextureError::MissingResource("RuntimeTextureRegistry"))?;
        let limits = registry.limits().clone();
        let handle = registry.create(width, height, format, &limits)?;
        Ok(Self {
            handle,
            width,
            height,
            format,
            sample_count: 1,
            dropped: registry.dropped_handles(),
        })
    }

    /// Width of the texture in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Height of the texture in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Set a single pixel in the CPU-side buffer.
    pub fn set_pixel(&self, ctx: &mut ScriptCtx<'_>, x: u32, y: u32, color: Color) -> Result<(), RuntimeTextureError> {
        if x >= self.width || y >= self.height {
            return Err(RuntimeTextureError::PixelOutOfBounds { x, y });
        }
        let mut registry = ctx
            .resource_mut::<RuntimeTextureRegistry>()
            .ok_or(RuntimeTextureError::MissingResource("RuntimeTextureRegistry"))?;
        if registry.set_pixel(self.handle, x, y, color.r(), color.g(), color.b(), color.a()) {
            Ok(())
        } else {
            Err(RuntimeTextureError::InvalidHandle)
        }
    }

    /// Get a single pixel from the CPU-side buffer.
    pub fn get_pixel(&self, ctx: &ScriptCtx<'_>, x: u32, y: u32) -> Result<Color, RuntimeTextureError> {
        if x >= self.width || y >= self.height {
            return Err(RuntimeTextureError::PixelOutOfBounds { x, y });
        }
        let registry = ctx
            .resource::<RuntimeTextureRegistry>()
            .ok_or(RuntimeTextureError::MissingResource("RuntimeTextureRegistry"))?;
        let px = registry
            .get_pixel(self.handle, x, y)
            .ok_or(RuntimeTextureError::InvalidHandle)?;
        Ok(acacia_core::engine::color(px[0], px[1], px[2], px[3]))
    }

    /// Replace the entire CPU pixel buffer with raw byte data.
    pub fn set_pixels(&self, ctx: &mut ScriptCtx<'_>, data: &[u8]) -> Result<(), RuntimeTextureError> {
        let expected = (self.width as usize) * (self.height as usize) * self.format.bytes_per_pixel();
        if data.len() != expected {
            return Err(RuntimeTextureError::DataLengthMismatch {
                expected,
                found: data.len(),
            });
        }
        let mut registry = ctx
            .resource_mut::<RuntimeTextureRegistry>()
            .ok_or(RuntimeTextureError::MissingResource("RuntimeTextureRegistry"))?;
        if registry.set_pixels(self.handle, data) {
            Ok(())
        } else {
            Err(RuntimeTextureError::InvalidHandle)
        }
    }

    /// Copy the CPU pixel buffer into a new byte vector.
    pub fn get_pixels(&self, ctx: &ScriptCtx<'_>) -> Result<Vec<u8>, RuntimeTextureError> {
        let registry = ctx
            .resource::<RuntimeTextureRegistry>()
            .ok_or(RuntimeTextureError::MissingResource("RuntimeTextureRegistry"))?;
        registry
            .get_pixels(self.handle)
            .map(<[u8]>::to_vec)
            .ok_or(RuntimeTextureError::InvalidHandle)
    }

    /// Mark the CPU pixel buffer dirty so the host uploads it to the GPU
    /// before the next draw or read. No GPU call runs inside this method.
    pub fn apply(&self, ctx: &mut ScriptCtx<'_>) -> Result<(), RuntimeTextureError> {
        let mut registry = ctx
            .resource_mut::<RuntimeTextureRegistry>()
            .ok_or(RuntimeTextureError::MissingResource("RuntimeTextureRegistry"))?;
        let entry = registry
            .get_mut(self.handle)
            .ok_or(RuntimeTextureError::InvalidHandle)?;
        RuntimeTextureState::of_mut(entry).gpu_dirty = true;
        Ok(())
    }

    /// Set the texture filtering mode.
    pub fn set_filter_mode(&self, ctx: &mut ScriptCtx<'_>, mode: TextureFilterMode) -> Result<(), RuntimeTextureError> {
        let mut registry = ctx
            .resource_mut::<RuntimeTextureRegistry>()
            .ok_or(RuntimeTextureError::MissingResource("RuntimeTextureRegistry"))?;
        let entry = registry
            .get_mut(self.handle)
            .ok_or(RuntimeTextureError::InvalidHandle)?;
        entry.filter_mode = mode;
        Ok(())
    }

    /// Set the texture wrap mode.
    pub fn set_wrap_mode(&self, ctx: &mut ScriptCtx<'_>, mode: TextureWrapMode) -> Result<(), RuntimeTextureError> {
        let mut registry = ctx
            .resource_mut::<RuntimeTextureRegistry>()
            .ok_or(RuntimeTextureError::MissingResource("RuntimeTextureRegistry"))?;
        let entry = registry
            .get_mut(self.handle)
            .ok_or(RuntimeTextureError::InvalidHandle)?;
        entry.wrap_mode = mode;
        Ok(())
    }

    pub(crate) fn handle(&self) -> RuntimeTextureHandle {
        self.handle
    }

    pub(crate) fn format(&self) -> TextureFormat {
        self.format
    }

    pub(crate) fn sample_count(&self) -> u32 {
        self.sample_count
    }
}

impl From<&RuntimeTexture> for TextureRef {
    fn from(texture: &RuntimeTexture) -> Self {
        texture_ref_from_parts(TextureRefParts::RuntimeTexture(texture.handle.value()))
    }
}

impl Drop for RuntimeTexture {
    fn drop(&mut self) {
        self.dropped.push(self.handle);
    }
}

#[cfg(test)]
#[path = "tests/runtime_texture.rs"]
mod tests;
