//! Diffuse irradiance cubemap for image-based lighting.
//!
//! Holds the cosine-convolved (Lambertian) irradiance of the source
//! environment cubemap. Unlike the specular prefilter this is a single
//! small mip: diffuse irradiance is extremely low-frequency, so a 32x32
//! face is ample and a mip chain would be wasted memory.
//!
//! The stored value is the irradiance pre-divided by PI, so the deferred
//! lighting shader can multiply directly by albedo (and the energy-
//! conserving `kd` term) without a further `1/PI`. A constant white
//! environment convolves to ~white (see `irradiance.wgsl` for the
//! normalization derivation).
//!
//! Build cost is one compute dispatch covering all 6 faces per call to
//! [`IblDiffuseIrradiance::build_from`]; production code calls this once
//! at startup or when the skybox cube changes, alongside the prefilter.

use acacia_ecs::Resource;
use acacia_gpu::GpuDevice;

/// Edge length of each irradiance cube face. 32 is the common choice:
/// diffuse irradiance is band-limited, so larger faces add no detail.
pub const IRRADIANCE_FACE_SIZE: u32 = 32;

/// Resource holding the diffuse irradiance cubemap.
pub struct IblDiffuseIrradiance {
    pub texture: wgpu::Texture,
    /// Single-mip Cube view; shaders sample it in the surface normal
    /// direction to fetch incoming diffuse irradiance.
    pub view: wgpu::TextureView,
    pub sampler: wgpu::Sampler,
}

impl Resource for IblDiffuseIrradiance {}

impl IblDiffuseIrradiance {
    /// Allocate the destination cubemap without populating it. Used by
    /// callers that want the resource before a source cube is available;
    /// the texture is left as transparent black.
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

    /// Build an irradiance cube from a source environment cubemap view.
    ///
    /// The source view must be a `TextureViewDimension::Cube` view of a
    /// `Float`-sampleable texture. A single compute dispatch convolves all
    /// 6 destination faces against the source cube with a cosine-weighted
    /// hemisphere integral.
    pub fn build_from(gpu: &GpuDevice, source_cube_view: &wgpu::TextureView) -> Self {
        let device = gpu.device();
        let queue = gpu.queue();

        let texture = Self::create_destination(device);
        let view = Self::create_full_view(&texture);
        let sampler = Self::create_sampler(device);

        let source_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ibl_irradiance_source_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ibl_irradiance_bgl"),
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

        let shader_source = include_str!(concat!(env!("OUT_DIR"), "/shaders/ibl/irradiance.wgsl"));
        let shader_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ibl_irradiance_shader"),
            source: wgpu::ShaderSource::Wgsl(shader_source.into()),
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ibl_irradiance_layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("ibl_irradiance_pipeline"),
            layout: Some(&pipeline_layout),
            module: &shader_module,
            entry_point: Some("cs_main"),
            compilation_options: Default::default(),
            cache: None,
        });

        // face_size packed in a vec4 uniform (.x used; rest padding to keep
        // the 16-byte minimum uniform alignment without a named struct).
        let params = [IRRADIANCE_FACE_SIZE as f32, 0.0, 0.0, 0.0];
        let params_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ibl_irradiance_params"),
            size: std::mem::size_of::<[f32; 4]>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&params_buffer, 0, bytemuck::bytes_of(&params));

        let face_view = texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("ibl_irradiance_face_view"),
            format: Some(wgpu::TextureFormat::Rgba16Float),
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            base_mip_level: 0,
            mip_level_count: Some(1),
            base_array_layer: 0,
            array_layer_count: Some(6),
            ..Default::default()
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ibl_irradiance_bg"),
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
                    resource: wgpu::BindingResource::TextureView(&face_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: params_buffer.as_entire_binding(),
                },
            ],
        });

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("ibl_irradiance_encoder"),
        });
        {
            let wg = IRRADIANCE_FACE_SIZE.div_ceil(8);
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("ibl_irradiance_pass"),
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
            label: Some("ibl_diffuse_irradiance"),
            size: wgpu::Extent3d {
                width: IRRADIANCE_FACE_SIZE,
                height: IRRADIANCE_FACE_SIZE,
                depth_or_array_layers: 6,
            },
            mip_level_count: 1,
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
            label: Some("ibl_diffuse_irradiance_cube_view"),
            dimension: Some(wgpu::TextureViewDimension::Cube),
            array_layer_count: Some(6),
            mip_level_count: Some(1),
            ..Default::default()
        })
    }

    fn create_sampler(device: &wgpu::Device) -> wgpu::Sampler {
        device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ibl_diffuse_irradiance_sampler"),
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
    fn irradiance_size_constant() {
        assert_eq!(IRRADIANCE_FACE_SIZE, 32);
    }

    /// GPU smoke test: allocate an empty irradiance cube and verify its
    /// dimensions/format match what the lighting shader expects.
    #[test]
    fn irradiance_empty_has_correct_shape() {
        let Ok(gpu) = GpuDevice::new(None) else {
            eprintln!("skipping irradiance GPU smoke test: no adapter available");
            return;
        };
        let irr = IblDiffuseIrradiance::new_empty(&gpu);
        assert_eq!(irr.texture.mip_level_count(), 1);
        assert_eq!(irr.texture.depth_or_array_layers(), 6);
        assert_eq!(irr.texture.size().width, IRRADIANCE_FACE_SIZE);
        assert_eq!(irr.texture.format(), wgpu::TextureFormat::Rgba16Float);
    }
}
