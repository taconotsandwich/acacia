use acacia_gpu::{GpuDevice, api};
use acacia_light3d::{
    EnvironmentLighting, IblPrefilteredEnv, PREFILTER_BASE_SIZE, PREFILTER_MIP_COUNT,
};
use glam::Vec3;

pub(crate) fn reflection_sky(gpu: &GpuDevice, color: Vec3) -> EnvironmentLighting {
    let texture = gpu
        .create_texture(&api::TextureDescriptor {
            label: Some("reflection fixture sky"),
            size: api::Extent3d {
                width: PREFILTER_BASE_SIZE,
                height: PREFILTER_BASE_SIZE,
                depth_or_array_layers: 6,
            },
            mip_level_count: PREFILTER_MIP_COUNT,
            sample_count: 1,
            dimension: api::TextureDimension::D2,
            format: api::TextureFormat::Rgba16Float,
            usage: api::TextureUsages::TEXTURE_BINDING | api::TextureUsages::COPY_DST,
            view_formats: &[],
        })
        .unwrap();
    fill_sky(gpu, &texture, color);
    let view = texture.create_view(&api::TextureViewDescriptor {
        dimension: Some(api::TextureViewDimension::Cube),
        ..Default::default()
    });
    let sampler = gpu
        .create_sampler(&api::SamplerDescriptor {
            mag_filter: api::FilterMode::Linear,
            min_filter: api::FilterMode::Linear,
            mipmap_filter: api::MipmapFilterMode::Linear,
            ..Default::default()
        })
        .unwrap();
    EnvironmentLighting {
        cube: IblPrefilteredEnv {
            texture,
            view,
            sampler,
        },
        sh: gpu
            .create_buffer_init(&api::BufferInitDescriptor {
                label: Some("reflection fixture zero diffuse"),
                contents: &[0; 144],
                usage: api::BufferUsages::UNIFORM,
            })
            .unwrap(),
        version: 1,
    }
}

pub(crate) fn fill_sky(gpu: &GpuDevice, texture: &api::Texture, color: Vec3) {
    for mip in 0..PREFILTER_MIP_COUNT {
        let edge = PREFILTER_BASE_SIZE >> mip;
        let pixel =
            [color.x, color.y, color.z, 1.0].map(|value| half::f16::from_f32(value).to_bits());
        let data = pixel.repeat((edge * edge * 6) as usize);
        gpu.write_texture(
            api::TexelCopyTextureInfo {
                texture,
                mip_level: mip,
                origin: api::Origin3d { x: 0, y: 0, z: 0 },
                aspect: api::TextureAspect::All,
            },
            bytemuck::cast_slice(&data),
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
        )
        .unwrap();
    }
}
