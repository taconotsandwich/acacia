//! BRDF LUT for image-based lighting (IBL).
//!
//! Generates the 2D split-sum approximation LUT used in deferred lighting
//! and the SSR off-screen fallback. The LUT is parameterised by
//! `(NdotV, roughness)` on each axis and stores `(scale, bias)` in the
//! red and green channels of an `Rgba16Float` texture. (`Rg16Float` is
//! not in the wgpu baseline storage-format set, so `.ba` are unused.)
//!
//! The LUT is roughness/material-independent — it only depends on the GGX
//! distribution + Schlick Fresnel — so it can be computed once at engine
//! startup and reused for every frame.

use acacia_ecs::Resource;
use acacia_gpu::GpuDevice;

/// Resolution of the BRDF LUT texture. 256x256 is the standard size in
/// the literature; smaller resolutions show visible banding at low
/// roughness, larger sizes waste memory.
pub const BRDF_LUT_SIZE: u32 = 256;

/// Resource holding the GPU-side BRDF LUT.
///
/// Created once at startup via [`IblBrdfLut::new`] and exposed as a
/// resource so the deferred lighting and SSR features can sample it
/// without re-running the compute pass each frame.
pub struct IblBrdfLut {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub sampler: wgpu::Sampler,
}

impl Resource for IblBrdfLut {}

impl IblBrdfLut {
    /// Build the BRDF LUT by running the split-sum integration compute
    /// shader once. Allocates a `BRDF_LUT_SIZE`x`BRDF_LUT_SIZE`
    /// `Rgba16Float` texture and dispatches `brdf_lut.wgsl` to fill it.
    pub fn new(gpu: &GpuDevice) -> Self {
        let device = gpu.device();
        let queue = gpu.queue();

        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ibl_brdf_lut"),
            size: wgpu::Extent3d {
                width: BRDF_LUT_SIZE,
                height: BRDF_LUT_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("ibl_brdf_lut_view"),
            ..Default::default()
        });

        // Filtering linear in both axes; the LUT is used as a smooth
        // 2D lookup so bilinear filtering is appropriate.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ibl_brdf_lut_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ibl_brdf_lut_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::StorageTexture {
                    access: wgpu::StorageTextureAccess::WriteOnly,
                    format: wgpu::TextureFormat::Rgba16Float,
                    view_dimension: wgpu::TextureViewDimension::D2,
                },
                count: None,
            }],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ibl_brdf_lut_bg"),
            layout: &bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            }],
        });

        let shader_source = include_str!(concat!(env!("OUT_DIR"), "/shaders/ibl/brdf_lut.wgsl"));
        let shader_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ibl_brdf_lut_shader"),
            source: wgpu::ShaderSource::Wgsl(shader_source.into()),
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ibl_brdf_lut_layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("ibl_brdf_lut_pipeline"),
            layout: Some(&pipeline_layout),
            module: &shader_module,
            entry_point: Some("cs_main"),
            compilation_options: Default::default(),
            cache: None,
        });

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("ibl_brdf_lut_encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("ibl_brdf_lut_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            let wg = BRDF_LUT_SIZE.div_ceil(8);
            pass.dispatch_workgroups(wg, wg, 1);
        }
        queue.submit(std::iter::once(encoder.finish()));

        Self {
            texture,
            view,
            sampler,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brdf_lut_size_constant() {
        assert_eq!(BRDF_LUT_SIZE, 256);
    }

    /// Smoke test that builds the LUT on a real GPU when an adapter is
    /// available. Skipped when no adapter is present so headless CI
    /// without graphics still passes.
    #[test]
    fn brdf_lut_builds_on_gpu() {
        let Ok(gpu) = GpuDevice::new(None) else {
            eprintln!("skipping brdf_lut GPU smoke test: no adapter available");
            return;
        };
        let lut = IblBrdfLut::new(&gpu);
        assert_eq!(lut.texture.size().width, BRDF_LUT_SIZE);
        assert_eq!(lut.texture.size().height, BRDF_LUT_SIZE);
        assert_eq!(lut.texture.format(), wgpu::TextureFormat::Rgba16Float);
        // Format is Rgba16Float (not Rg16Float) because Rg16Float lacks
        // STORAGE_BINDING support in the baseline wgpu feature set; the
        // scale/bias values are written to .rg and the .ba channels are
        // unused but consume 4 bytes per texel anyway.
    }
}
