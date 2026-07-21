//! Prefiltered specular environment cubemap for image-based lighting.
//!
//! Each mip level holds the GGX-importance-sampled blur of the source
//! environment cubemap at a specific roughness, following the split-sum
//! approximation. Mip 0 is the "mirror" copy (roughness=0), and the last
//! mip is the blurriest (roughness=1) used as a coarse irradiance proxy
//! by the diffuse IBL fallback.
//!
//! The resource owns its own cubemap and exposes it as a single shared
//! view spanning the full mip chain plus a sampler. Build cost is one
//! compute dispatch per mip per call to [`IblPrefilteredEnv::build_from`];
//! production code calls this once at startup or when the skybox cube
//! changes.

use acacia_ecs::Resource;
use acacia_gpu::GpuDevice;

/// Edge length of mip 0 of the prefiltered cube. 128 is the common
/// choice in real-time IBL literature: large enough to reflect coarse
/// features at low roughness, small enough that the 6-mip chain fits in
/// well under 1 MiB of GPU memory.
pub const PREFILTER_BASE_SIZE: u32 = 128;

/// Number of mip levels. With base size 128 the chain is
/// 128/64/32/16/8/4, mapping linearly to roughness in [0, 1].
pub const PREFILTER_MIP_COUNT: u32 = 6;

/// Resource holding the prefiltered specular environment cubemap.
pub struct IblPrefilteredEnv {
    pub texture: wgpu::Texture,
    /// Single full-mip-chain Cube view. Shaders sample with an explicit
    /// `lod = roughness * (PREFILTER_MIP_COUNT - 1)` to pick the right
    /// roughness band.
    pub view: wgpu::TextureView,
    pub sampler: wgpu::Sampler,
}

impl Resource for IblPrefilteredEnv {}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PrefilterParams {
    roughness: f32,
    face_size: f32,
    _pad0: f32,
    _pad1: f32,
}

impl IblPrefilteredEnv {
    /// Allocate the destination cubemap without populating it. Used by
    /// callers that want to construct the resource before a source cube
    /// is available; the texture is filled with zeroes (transparent black).
    pub fn new_empty(gpu: &GpuDevice) -> Self {
        let device = gpu.device();
        let texture = Self::create_destination(device);
        let view = Self::create_full_view(&texture);
        let sampler = Self::create_sampler(device);
        Self {
            texture,
            view,
            sampler,
        }
    }

    /// Build a prefiltered cube from a source environment cubemap view.
    ///
    /// The source view must be a `TextureViewDimension::Cube` view of a
    /// `Float`-sampleable texture. Each destination mip is filled by one
    /// compute dispatch that integrates GGX importance samples against
    /// the source cube; the per-mip roughness is `mip / (MIP_COUNT-1)`.
    pub fn build_from(gpu: &GpuDevice, source_cube_view: &wgpu::TextureView) -> Self {
        let device = gpu.device();
        let queue = gpu.queue();

        let texture = Self::create_destination(device);
        let view = Self::create_full_view(&texture);
        let sampler = Self::create_sampler(device);

        let source_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ibl_prefilter_source_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ibl_prefilter_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::Cube,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba16Float,
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        let shader_source =
            include_str!(concat!(env!("OUT_DIR"), "/shaders/ibl/prefilter_env.wgsl"));
        let shader_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ibl_prefilter_shader"),
            source: wgpu::ShaderSource::Wgsl(shader_source.into()),
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ibl_prefilter_layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("ibl_prefilter_pipeline"),
            layout: Some(&pipeline_layout),
            module: &shader_module,
            entry_point: Some("cs_main"),
            compilation_options: Default::default(),
            cache: None,
        });

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("ibl_prefilter_encoder"),
        });

        // One dispatch per mip; each dispatch covers all 6 cube faces by
        // walking gid.z in [0, 6).
        let max_mip = (PREFILTER_MIP_COUNT - 1) as f32;
        for mip in 0..PREFILTER_MIP_COUNT {
            let face_size = (PREFILTER_BASE_SIZE >> mip).max(1);
            let roughness = if max_mip <= 0.0 {
                0.0
            } else {
                mip as f32 / max_mip
            };

            let mip_view = texture.create_view(&wgpu::TextureViewDescriptor {
                label: Some("ibl_prefilter_mip_view"),
                format: Some(wgpu::TextureFormat::Rgba16Float),
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                base_mip_level: mip,
                mip_level_count: Some(1),
                base_array_layer: 0,
                array_layer_count: Some(6),
                ..Default::default()
            });

            let params = PrefilterParams {
                roughness,
                face_size: face_size as f32,
                _pad0: 0.0,
                _pad1: 0.0,
            };
            let params_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("ibl_prefilter_params"),
                size: std::mem::size_of::<PrefilterParams>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            queue.write_buffer(&params_buffer, 0, bytemuck::bytes_of(&params));

            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("ibl_prefilter_bg"),
                layout: &bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(source_cube_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&source_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&mip_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: params_buffer.as_entire_binding(),
                    },
                ],
            });

            let wg = face_size.div_ceil(8);
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("ibl_prefilter_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(wg, wg, 6);
        }

        queue.submit(std::iter::once(encoder.finish()));

        Self {
            texture,
            view,
            sampler,
        }
    }

    fn create_destination(device: &wgpu::Device) -> wgpu::Texture {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ibl_prefiltered_env"),
            size: wgpu::Extent3d {
                width: PREFILTER_BASE_SIZE,
                height: PREFILTER_BASE_SIZE,
                depth_or_array_layers: 6,
            },
            mip_level_count: PREFILTER_MIP_COUNT,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        })
    }

    fn create_full_view(texture: &wgpu::Texture) -> wgpu::TextureView {
        texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("ibl_prefiltered_env_cube_view"),
            dimension: Some(wgpu::TextureViewDimension::Cube),
            array_layer_count: Some(6),
            mip_level_count: Some(PREFILTER_MIP_COUNT),
            ..Default::default()
        })
    }

    fn create_sampler(device: &wgpu::Device) -> wgpu::Sampler {
        device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ibl_prefiltered_env_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefilter_size_constants() {
        assert_eq!(PREFILTER_BASE_SIZE, 128);
        assert_eq!(PREFILTER_MIP_COUNT, 6);
        // The chain must terminate at 4x4 so the GGX integrator still
        // has enough pixels to be meaningful at maximum roughness.
        assert_eq!(
            PREFILTER_BASE_SIZE >> (PREFILTER_MIP_COUNT - 1),
            4,
            "highest mip must be 4x4 for IBL to remain useful"
        );
    }

    /// GPU smoke test: allocate an empty prefiltered cube and verify its
    /// mip-level/face counts match what the shaders expect.
    #[test]
    fn prefilter_empty_has_correct_mip_count() {
        let Ok(gpu) = GpuDevice::new(None) else {
            eprintln!("skipping prefilter GPU smoke test: no adapter available");
            return;
        };
        let prefilter = IblPrefilteredEnv::new_empty(&gpu);
        assert_eq!(prefilter.texture.mip_level_count(), PREFILTER_MIP_COUNT);
        assert_eq!(prefilter.texture.depth_or_array_layers(), 6);
        assert_eq!(prefilter.texture.size().width, PREFILTER_BASE_SIZE);
        assert_eq!(prefilter.texture.format(), wgpu::TextureFormat::Rgba16Float);
    }

    /// GPU smoke test: build a prefiltered cube from a small constant
    /// source cube and verify the build succeeds without GPU errors.
    /// The actual mip-content correctness is covered by the visual SSR
    /// snapshot in `acacia-material`.
    #[test]
    fn prefilter_build_from_source_runs() {
        let Ok(gpu) = GpuDevice::new(None) else {
            eprintln!("skipping prefilter GPU build test: no adapter available");
            return;
        };
        // 4x4x6 constant-grey source cube, Rgba16Float so the shader's
        // textureSampleLevel call has a filterable Float texture to bind.
        let source = gpu.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("ibl_prefilter_test_source"),
            size: wgpu::Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 6,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        // Fill all faces with a constant grey. Rgba16Float = 8 bytes/texel.
        let grey: [u16; 4] = [
            half::f16::from_f32(0.5).to_bits(),
            half::f16::from_f32(0.5).to_bits(),
            half::f16::from_f32(0.5).to_bits(),
            half::f16::from_f32(1.0).to_bits(),
        ];
        let mut data = Vec::with_capacity(4 * 4 * 8);
        for _ in 0..(4 * 4) {
            for h in &grey {
                data.extend_from_slice(&h.to_le_bytes());
            }
        }
        for face in 0..6 {
            gpu.queue().write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &source,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: 0,
                        z: face,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * 8),
                    rows_per_image: Some(4),
                },
                wgpu::Extent3d {
                    width: 4,
                    height: 4,
                    depth_or_array_layers: 1,
                },
            );
        }
        let source_view = source.create_view(&wgpu::TextureViewDescriptor {
            label: Some("ibl_prefilter_test_source_view"),
            dimension: Some(wgpu::TextureViewDimension::Cube),
            array_layer_count: Some(6),
            ..Default::default()
        });

        let prefilter = IblPrefilteredEnv::build_from(&gpu, &source_view);
        assert_eq!(prefilter.texture.mip_level_count(), PREFILTER_MIP_COUNT);
    }
}
