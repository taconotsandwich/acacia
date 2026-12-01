use acacia_gpu::{GpuDevice, api};
use acacia_light3d::{EnvironmentLighting, IblPrefilteredEnv, PREFILTER_BASE_SIZE, PREFILTER_MIP_COUNT};
use glam::Vec3;

pub(crate) fn reflection_sky(gpu: &GpuDevice, color: Vec3) -> EnvironmentLighting {
    let texture = gpu
        .create_texture(
            &acacia_rhi::TextureDescriptor::new(
                acacia_rhi::Extent3d {
                    width: PREFILTER_BASE_SIZE,
                    height: PREFILTER_BASE_SIZE,
                    depth_or_array_layers: 6,
                },
                acacia_rhi::TextureDimension::D2,
                acacia_rhi::TextureFormat::Rgba16Float,
                acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::COPY_DST,
            )
            .with_label("reflection fixture sky")
            .with_mip_level_count(PREFILTER_MIP_COUNT),
        )
        .unwrap();
    fill_sky(gpu, &texture, color);
    let view = texture.create_view(&acacia_rhi::TextureViewDescriptor {
        dimension: Some(acacia_rhi::TextureViewDimension::Cube),
        ..Default::default()
    });
    let sampler = gpu
        .create_sampler(&acacia_rhi::SamplerDescriptor {
            mag_filter: acacia_core::FilterMode::Linear,
            min_filter: acacia_core::FilterMode::Linear,
            mipmap_filter: acacia_core::FilterMode::Linear,
            ..Default::default()
        })
        .unwrap();
    EnvironmentLighting {
        cube: IblPrefilteredEnv { texture, view, sampler },
        sh: gpu
            .create_buffer_init(&api::BufferInitDescriptor {
                label: Some("reflection fixture zero diffuse"),
                contents: &[0; 144],
                usage: acacia_rhi::BufferUsages::UNIFORM,
            })
            .unwrap(),
        version: 1,
    }
}

pub(crate) fn fill_sky(gpu: &GpuDevice, texture: &api::Texture, color: Vec3) {
    for mip in 0..PREFILTER_MIP_COUNT {
        let edge = PREFILTER_BASE_SIZE >> mip;
        let pixel = [color.x, color.y, color.z, 1.0].map(|value| half::f16::from_f32(value).to_bits());
        let data = pixel.repeat((edge * edge * 6) as usize);
        gpu.write_texture(
            api::TexelCopyTextureInfo {
                texture,
                mip_level: mip,
                origin: acacia_rhi::Origin3d { x: 0, y: 0, z: 0 },
                aspect: acacia_rhi::TextureAspect::All,
            },
            bytemuck::cast_slice(&data),
            acacia_rhi::BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(edge * 8),
                rows_per_image: Some(edge),
            },
            acacia_rhi::Extent3d {
                width: edge,
                height: edge,
                depth_or_array_layers: 6,
            },
        )
        .unwrap();
    }
}
