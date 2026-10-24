//! Prefiltered specular environment cubemap for image-based lighting.

use acacia_ecs::Resource;
use acacia_gpu::api::{Sampler, Texture, TextureDescriptor, TextureView, TextureViewDescriptor};
use acacia_gpu::{
    AddressMode, GpuDevice, GpuError, GpuFilterMode, MipmapFilterMode, SamplerDescriptor,
    TextureDimension, TextureFormat, TextureUsages, TextureViewDimension,
};

pub const PREFILTER_BASE_SIZE: u32 = 128;
pub const PREFILTER_MIP_COUNT: u32 = 6;

/// The environment's specular lighting: each mip holds the environment
/// filtered for one roughness, from a mirror in the first to the roughest in
/// the last. [`IblFilter`](crate::IblFilter) fills it.
#[derive(Clone)]
pub struct IblPrefilteredEnv {
    pub texture: Texture,
    pub view: TextureView,
    pub sampler: Sampler,
}

impl Resource for IblPrefilteredEnv {}

impl IblPrefilteredEnv {
    pub fn new_empty(gpu: &GpuDevice) -> Result<Self, GpuError> {
        let texture = gpu.create_texture(&TextureDescriptor {
            label: Some("ibl_prefiltered_env"),
            size: acacia_gpu::Extent3d {
                width: PREFILTER_BASE_SIZE,
                height: PREFILTER_BASE_SIZE,
                depth_or_array_layers: 6,
            },
            mip_level_count: PREFILTER_MIP_COUNT,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba16Float,
            usage: TextureUsages::STORAGE_BINDING
                | TextureUsages::TEXTURE_BINDING
                | TextureUsages::COPY_SRC,
            view_formats: &[],
        })?;
        let view = texture.create_view(&TextureViewDescriptor {
            label: Some("ibl_prefiltered_env_cube_view"),
            dimension: Some(TextureViewDimension::Cube),
            array_layer_count: Some(6),
            mip_level_count: Some(PREFILTER_MIP_COUNT),
            ..Default::default()
        });
        let sampler = gpu.create_sampler(&SamplerDescriptor {
            label: Some("ibl_prefiltered_env_sampler"),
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
#[path = "tests/ibl_prefilter/mod.rs"]
mod tests;
