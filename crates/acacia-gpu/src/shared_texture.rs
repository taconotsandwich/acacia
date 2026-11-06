//! Textures whose memory a device in another process maps.

use acacia_rhi::{MemoryIntent, SharedTextureMemory, TextureHandle};

use crate::{
    api::{Texture, TextureDescriptor},
    device::GpuDevice,
    error::GpuError,
};

impl GpuDevice {
    /// Creates a texture whose memory a device in another process can import, and that memory
    /// to hand over.
    ///
    /// The texture is one plain 2D colour image (see
    /// [`acacia_rhi::validate_shared_texture_descriptor`]). Each process orders only its own use
    /// of it. A backend that cannot share textures answers [`acacia_rhi::RhiError::Unsupported`].
    pub fn create_shared_texture(
        &self,
        descriptor: &TextureDescriptor<'_>,
    ) -> Result<(Texture, SharedTextureMemory), GpuError> {
        let (raw, memory) = self.checked(
            self.raw_device()
                .create_shared_texture(&descriptor.to_rhi(MemoryIntent::GpuOnly)),
        )?;
        Ok((self.shared_texture(raw, descriptor), memory))
    }

    /// Imports memory a device exported with [`GpuDevice::create_shared_texture`] for the same
    /// descriptor. Memory another adapter or driver exported is refused.
    pub fn import_shared_texture(
        &self,
        descriptor: &TextureDescriptor<'_>,
        memory: SharedTextureMemory,
    ) -> Result<Texture, GpuError> {
        let raw = self.checked(
            self.raw_device()
                .import_shared_texture(&descriptor.to_rhi(MemoryIntent::GpuOnly), memory),
        )?;
        Ok(self.shared_texture(raw, descriptor))
    }

    fn shared_texture(&self, raw: TextureHandle, descriptor: &TextureDescriptor<'_>) -> Texture {
        Texture::new(
            raw,
            self.raw_device().clone(),
            descriptor.size,
            descriptor.mip_level_count,
            descriptor.sample_count,
            descriptor.dimension,
            descriptor.format,
            descriptor.usage,
        )
    }
}

#[cfg(all(test, unix))]
#[path = "tests/shared_texture/mod.rs"]
mod tests;
