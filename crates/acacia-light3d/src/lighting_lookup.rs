//! The single BRDF and LTC lookup used by a lighting group.

use std::collections::BTreeSet;

use acacia_core::FilterMode;
use acacia_gpu::GpuDevice;
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindingResource, ComputePassDescriptor, ComputePipelineDescriptor,
    PipelineCompilationOptions, PipelineLayoutDescriptor, Sampler, ShaderModuleDescriptor, Texture, TextureView,
};
use acacia_rhi::{
    AddressMode, SamplerDescriptor, ShaderStages, StorageTextureAccess, TextureDimension, TextureFormat, TextureUsages,
    TextureViewDimension,
};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, TextureDescriptor, TextureViewDescriptor,
};
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};

pub const BRDF_LUT_SIZE: u32 = 256;
const LTC_SIZE: usize = 64;
const LOOKUP_LAYERS: u32 = 3;
const TEXEL_BYTES: usize = 8;
mod ltc;

/// Layer zero is the full-resolution split-sum BRDF. The original two
/// 64-square LTC blocks occupy the top-left of layers one and two.
pub struct LightingLookup {
    pub texture: Texture,
    pub view: TextureView,
    pub sampler: Sampler,
    pub(crate) extent: acacia_rhi::Extent3d,
    pub(crate) revision: u64,
}

impl LightingLookup {
    pub fn extent(&self) -> acacia_rhi::Extent3d {
        self.extent
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn new(gpu: &GpuDevice, shaders: &ShaderLibrary) -> Result<Self, ShaderError> {
        let texture = gpu.create_texture(
            &TextureDescriptor::new(
                acacia_rhi::Extent3d {
                    width: BRDF_LUT_SIZE,
                    height: BRDF_LUT_SIZE,
                    depth_or_array_layers: LOOKUP_LAYERS,
                },
                TextureDimension::D2,
                TextureFormat::Rgba16Float,
                TextureUsages::STORAGE_BINDING
                    | TextureUsages::TEXTURE_BINDING
                    | TextureUsages::COPY_DST
                    | TextureUsages::COPY_SRC,
            )
            .with_label("lighting_lookup"),
        )?;
        gpu.write_texture(
            acacia_gpu::api::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: acacia_rhi::Origin3d { x: 0, y: 0, z: 1 },
                aspect: acacia_rhi::TextureAspect::All,
            },
            &ltc_layers(),
            acacia_rhi::BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(BRDF_LUT_SIZE * TEXEL_BYTES as u32),
                rows_per_image: Some(BRDF_LUT_SIZE),
            },
            acacia_rhi::Extent3d {
                width: BRDF_LUT_SIZE,
                height: BRDF_LUT_SIZE,
                depth_or_array_layers: 2,
            },
        )?;
        let brdf = texture.create_view(&TextureViewDescriptor {
            label: Some("lighting_lookup_brdf_target".into()),
            dimension: Some(TextureViewDimension::D2),
            base_array_layer: 0,
            array_layer_count: Some(1),
            ..Default::default()
        });
        integrate_brdf(gpu, shaders, &brdf)?;
        let view = texture.create_view(&TextureViewDescriptor {
            label: Some("lighting_lookup".into()),
            dimension: Some(TextureViewDimension::D2Array),
            array_layer_count: Some(LOOKUP_LAYERS),
            ..Default::default()
        });
        let sampler = gpu.create_sampler(&SamplerDescriptor {
            label: Some("lighting_lookup_sampler".into()),
            address_mode_u: AddressMode::ClampToEdge,
            address_mode_v: AddressMode::ClampToEdge,
            address_mode_w: AddressMode::ClampToEdge,
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        })?;
        Ok(Self {
            texture,
            view,
            sampler,
            extent: acacia_rhi::Extent3d {
                width: BRDF_LUT_SIZE,
                height: BRDF_LUT_SIZE,
                depth_or_array_layers: LOOKUP_LAYERS,
            },
            revision: 0,
        })
    }
}

/// Define padding as zero; only the unchanged 64-square blocks are sampled.
fn ltc_layers() -> Vec<u8> {
    let side = BRDF_LUT_SIZE as usize;
    let mut layers = vec![0; side * side * 2 * TEXEL_BYTES];
    for (index, value) in ltc::CHANNELS.iter().flat_map(|part| part.iter()).enumerate() {
        let texel = index / 4;
        let layer = texel / (LTC_SIZE * LTC_SIZE);
        let row = (texel / LTC_SIZE) % LTC_SIZE;
        let column = texel % LTC_SIZE;
        let channel = index % 4;
        let target = ((layer * side * side + row * side + column) * 4 + channel) * 2;
        layers[target..target + 2].copy_from_slice(&value.to_le_bytes());
    }
    layers
}

/// The unchanged split-sum kernel writes its original D2 storage interface.
fn integrate_brdf(gpu: &GpuDevice, shaders: &ShaderLibrary, view: &TextureView) -> Result<(), ShaderError> {
    let bind_group_layout = gpu
        .create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::StorageTexture {
                    access: StorageTextureAccess::WriteOnly,
                    format: TextureFormat::Rgba16Float,
                    view_dimension: TextureViewDimension::D2,
                },
                count: None,
            }])
            .with_label("ibl_brdf_lut_bgl"),
        )
        .map_err(ShaderError::Gpu)?;
    let bind_group = gpu
        .create_bind_group(&BindGroupDescriptor {
            label: Some("ibl_brdf_lut_bg"),
            layout: &bind_group_layout,
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: BindingResource::TextureView(view),
            }],
        })
        .map_err(ShaderError::Gpu)?;

    let key = VariantKey::new("ibl_brdf_lut", BTreeSet::new());
    let package = shaders.package(&key)?;
    let shader = gpu
        .create_shader_module(&ShaderModuleDescriptor {
            label: Some("ibl_brdf_lut_shader"),
            package,
        })
        .map_err(ShaderError::Gpu)?;
    let pipeline_layout = gpu
        .create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("ibl_brdf_lut_layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        })
        .map_err(ShaderError::Gpu)?;
    let pipeline = gpu
        .create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("ibl_brdf_lut_pipeline"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("cs_main"),
            compilation_options: PipelineCompilationOptions::default(),
            cache: None,
        })
        .map_err(ShaderError::Gpu)?;

    let mut encoder = gpu.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
            label: Some("ibl_brdf_lut_pass"),
            ..Default::default()
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        let workgroups = BRDF_LUT_SIZE.div_ceil(8);
        pass.dispatch_workgroups(workgroups, workgroups, 1);
    }
    gpu.submit(encoder.finish()).map_err(ShaderError::Gpu)?;
    Ok(())
}

#[cfg(test)]
#[path = "tests/lighting_lookup/mod.rs"]
mod tests;
