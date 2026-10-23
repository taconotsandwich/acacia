//! Diffuse irradiance cubemap for image-based lighting.

use acacia_ecs::Resource;
use acacia_gpu::api::{Sampler, Texture, TextureDescriptor, TextureView, TextureViewDescriptor};
use acacia_gpu::{
    AddressMode, GpuDevice, GpuError, GpuFilterMode, MipmapFilterMode, SamplerDescriptor,
    TextureDimension, TextureFormat, TextureUsages, TextureViewDimension,
};

pub const IRRADIANCE_FACE_SIZE: u32 = 32;

/// The environment's diffuse lighting: the cosine-weighted irradiance over
/// the hemisphere around each direction, over pi. [`IblFilter`](crate::IblFilter)
/// fills it.
#[derive(Clone)]
pub struct IblDiffuseIrradiance {
    pub texture: Texture,
    pub view: TextureView,
    pub sampler: Sampler,
}

impl Resource for IblDiffuseIrradiance {}

impl IblDiffuseIrradiance {
    pub fn new_empty(gpu: &GpuDevice) -> Result<Self, GpuError> {
        let texture = gpu.create_texture(&TextureDescriptor {
            label: Some("ibl_diffuse_irradiance"),
            size: acacia_gpu::Extent3d {
                width: IRRADIANCE_FACE_SIZE,
                height: IRRADIANCE_FACE_SIZE,
                depth_or_array_layers: 6,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba16Float,
            usage: TextureUsages::STORAGE_BINDING
                | TextureUsages::TEXTURE_BINDING
                | TextureUsages::COPY_SRC,
            view_formats: &[],
        })?;
        let view = texture.create_view(&TextureViewDescriptor {
            label: Some("ibl_diffuse_irradiance_cube_view"),
            dimension: Some(TextureViewDimension::Cube),
            array_layer_count: Some(6),
            mip_level_count: Some(1),
            ..Default::default()
        });
        let sampler = gpu.create_sampler(&SamplerDescriptor {
            label: Some("ibl_diffuse_irradiance_sampler"),
            address_mode_u: AddressMode::ClampToEdge,
            address_mode_v: AddressMode::ClampToEdge,
            address_mode_w: AddressMode::ClampToEdge,
            mag_filter: GpuFilterMode::Linear,
            min_filter: GpuFilterMode::Linear,
            mipmap_filter: MipmapFilterMode::Linear,
            ..Default::default()
        })?;
        Ok(Self {
            texture,
            view,
            sampler,
        })
    }
}

#[cfg(test)]
#[path = "tests/ibl_irradiance/mod.rs"]
mod tests;
