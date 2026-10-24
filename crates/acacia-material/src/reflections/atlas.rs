use acacia_gpu::{api, GpuDevice};
use acacia_light3d::{ReflectionProbeData, PREFILTER_BASE_SIZE, PREFILTER_MIP_COUNT};
use acacia_shader::{ShaderError, ShaderLibrary};
use glam::Vec4;

pub(crate) struct ReflectionAtlas {
    pub texture: api::Texture,
    pub view: api::TextureView,
    pub sampler: api::Sampler,
    blank: api::Texture,
    layout: api::BindGroupLayout,
    pub pipeline: api::ComputePipeline,
}

impl ReflectionAtlas {
    pub fn new<'a>(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        probes: impl ExactSizeIterator<Item = &'a ReflectionProbeData>,
    ) -> Result<Self, ShaderError> {
        let texture = gpu.create_texture(&api::TextureDescriptor {
            label: Some("reflection_probe_array"),
            size: api::Extent3d {
                width: PREFILTER_BASE_SIZE,
                height: PREFILTER_BASE_SIZE,
                depth_or_array_layers: (probes.len() as u32 + 1) * 6,
            },
            mip_level_count: PREFILTER_MIP_COUNT,
            sample_count: 1,
            dimension: api::TextureDimension::D2,
            format: api::TextureFormat::Rgba16Float,
            usage: api::TextureUsages::TEXTURE_BINDING
                | api::TextureUsages::STORAGE_BINDING
                | api::TextureUsages::COPY_DST
                | api::TextureUsages::COPY_SRC,
            view_formats: &[],
        })?;
        for (probe, data) in probes.enumerate() {
            upload(gpu, &texture, probe as u32 + 1, data)?;
        }
        let blank = gpu.create_texture(&api::TextureDescriptor {
            label: Some("reflection_empty_sky"),
            size: api::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 6,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: api::TextureDimension::D2,
            format: api::TextureFormat::Rgba16Float,
            usage: api::TextureUsages::TEXTURE_BINDING | api::TextureUsages::COPY_DST,
            view_formats: &[],
        })?;
        gpu.write_texture(
            api::TexelCopyTextureInfo {
                texture: &blank,
                mip_level: 0,
                origin: api::Origin3d::default(),
                aspect: api::TextureAspect::All,
            },
            &[0; 48],
            api::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(8),
                rows_per_image: Some(1),
            },
            blank.size(),
        )?;
        let layout = gpu.create_bind_group_layout(&api::BindGroupLayoutDescriptor {
            label: Some("reflection_array_copy"),
            entries: &[
                api::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: api::ShaderStages::COMPUTE,
                    ty: api::BindingType::Texture {
                        sample_type: api::TextureSampleType::Float { filterable: true },
                        view_dimension: api::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                api::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: api::ShaderStages::COMPUTE,
                    ty: api::BindingType::StorageTexture {
                        access: api::StorageTextureAccess::WriteOnly,
                        format: api::TextureFormat::Rgba16Float,
                        view_dimension: api::TextureViewDimension::D2Array,
                    },
                    count: None,
                },
                api::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: api::ShaderStages::COMPUTE,
                    ty: api::BindingType::Sampler(api::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        })?;
        let pipeline_layout = gpu.create_pipeline_layout(&api::PipelineLayoutDescriptor {
            label: Some("reflection_array_copy"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        })?;
        let package = crate::shader_package::fixed(shaders, "reflection_array_copy")?;
        let module = gpu.create_shader_module(&api::ShaderModuleDescriptor {
            label: Some("reflection_array_copy"),
            package: &package,
        })?;
        let pipeline = gpu.create_compute_pipeline(&api::ComputePipelineDescriptor {
            label: Some("reflection_array_copy"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("cs_main"),
            compilation_options: Default::default(),
            cache: None,
        })?;
        let view = texture.create_view(&api::TextureViewDescriptor {
            dimension: Some(api::TextureViewDimension::CubeArray),
            ..Default::default()
        });
        let sampler = gpu.create_sampler(&api::SamplerDescriptor {
            label: Some("reflection_probe_sampler"),
            mag_filter: api::FilterMode::Linear,
            min_filter: api::FilterMode::Linear,
            mipmap_filter: api::MipmapFilterMode::Linear,
            ..Default::default()
        })?;
        Ok(Self {
            texture,
            view,
            sampler,
            blank,
            layout,
            pipeline,
        })
    }

    pub fn sky_groups(
        &self,
        gpu: &GpuDevice,
        sky: Option<&api::Texture>,
    ) -> Result<Vec<api::BindGroup>, acacia_gpu::GpuError> {
        (0..PREFILTER_MIP_COUNT)
            .map(|mip| {
                let source = sky
                    .unwrap_or(&self.blank)
                    .create_view(&api::TextureViewDescriptor {
                        dimension: Some(api::TextureViewDimension::D2Array),
                        base_mip_level: if sky.is_some() { mip } else { 0 },
                        mip_level_count: Some(1),
                        array_layer_count: Some(6),
                        ..Default::default()
                    });
                let destination = self.texture.create_view(&api::TextureViewDescriptor {
                    dimension: Some(api::TextureViewDimension::D2Array),
                    base_mip_level: mip,
                    mip_level_count: Some(1),
                    array_layer_count: Some(6),
                    ..Default::default()
                });
                gpu.create_bind_group(&api::BindGroupDescriptor {
                    label: Some("reflection_sky_copy"),
                    layout: &self.layout,
                    entries: &[
                        api::BindGroupEntry {
                            binding: 0,
                            resource: api::BindingResource::TextureView(&source),
                        },
                        api::BindGroupEntry {
                            binding: 1,
                            resource: api::BindingResource::TextureView(&destination),
                        },
                        api::BindGroupEntry {
                            binding: 2,
                            resource: api::BindingResource::Sampler(&self.sampler),
                        },
                    ],
                })
            })
            .collect()
    }
}

/// Stored probe mips already contain filtered radiance. Resample their
/// roughness levels into the common array without applying a second filter.
fn upload(
    gpu: &GpuDevice,
    texture: &api::Texture,
    layer: u32,
    data: &ReflectionProbeData,
) -> Result<(), acacia_gpu::GpuError> {
    for mip in 0..PREFILTER_MIP_COUNT {
        let edge = PREFILTER_BASE_SIZE >> mip;
        let lod = mip as f32 / (PREFILTER_MIP_COUNT - 1) as f32 * (data.mip_count() - 1) as f32;
        let low = lod.floor() as u32;
        let high = (low + 1).min(data.mip_count() - 1);
        let mut pixels = Vec::with_capacity((edge * edge * 24) as usize);
        for face in 0..6 {
            for y in 0..edge {
                for x in 0..edge {
                    let uv = [
                        (x as f32 + 0.5) / edge as f32,
                        (y as f32 + 0.5) / edge as f32,
                    ];
                    let value =
                        sample(data, low, face, uv).lerp(sample(data, high, face, uv), lod.fract());
                    pixels.extend(value.to_array().map(|v| {
                        half::f16::from_f32(if v.is_finite() {
                            v.clamp(0.0, 65504.0)
                        } else {
                            0.0
                        })
                        .to_bits()
                    }));
                }
            }
        }
        gpu.write_texture(
            api::TexelCopyTextureInfo {
                texture,
                mip_level: mip,
                origin: api::Origin3d {
                    x: 0,
                    y: 0,
                    z: layer * 6,
                },
                aspect: api::TextureAspect::All,
            },
            bytemuck::cast_slice(&pixels),
            api::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(edge * 8),
                rows_per_image: Some(edge),
            },
            api::Extent3d {
                width: edge,
                height: edge,
                depth_or_array_layers: 6,
            },
        )?;
    }
    Ok(())
}

fn sample(data: &ReflectionProbeData, mip: u32, face: u32, uv: [f32; 2]) -> Vec4 {
    let edge = data.face_size() >> mip;
    let offset: u32 = (0..mip)
        .map(|level| (data.face_size() >> level).pow(2) * 24)
        .sum();
    let xy = [uv[0] * edge as f32 - 0.5, uv[1] * edge as f32 - 0.5];
    let texel = |x: i32, y: i32| {
        let x = x.clamp(0, edge as i32 - 1) as u32;
        let y = y.clamp(0, edge as i32 - 1) as u32;
        let start = (offset + (face * edge * edge + y * edge + x) * 4) as usize;
        Vec4::from_array(std::array::from_fn(|i| {
            half::f16::from_bits(data.rgba16_float()[start + i]).to_f32()
        }))
    };
    let x = xy[0].floor() as i32;
    let y = xy[1].floor() as i32;
    texel(x, y)
        .lerp(texel(x + 1, y), xy[0] - xy[0].floor())
        .lerp(
            texel(x, y + 1).lerp(texel(x + 1, y + 1), xy[0] - xy[0].floor()),
            xy[1] - xy[1].floor(),
        )
}
