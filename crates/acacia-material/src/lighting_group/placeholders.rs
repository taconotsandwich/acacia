use super::*;

impl ShadowPlaceholders {
    pub(super) fn new(gpu: &GpuDevice) -> Result<Self, GpuError> {
        let single = depth_texture(gpu, "lighting_shadow_map_placeholder", 1)?;
        let cubes = depth_texture(gpu, "lighting_shadow_cubes_placeholder", 6)?;
        Ok(Self {
            atlas: view(&single, TextureViewDimension::D2),
            array: view(&single, TextureViewDimension::D2Array),
            cube_array: view(&cubes, TextureViewDimension::CubeArray),
            _single: single,
            _cubes: cubes,
            depth: gpu.create_sampler(&acacia_gpu::api::SamplerDescriptor {
                label: Some("shadow_depth_sampler"),
                ..Default::default()
            })?,
            comparison: gpu.create_sampler(&acacia_gpu::api::SamplerDescriptor {
                label: Some("shadow_comparison_sampler"),
                compare: Some(acacia_gpu::api::CompareFunction::LessEqual),
                mag_filter: acacia_gpu::api::FilterMode::Linear,
                min_filter: acacia_gpu::api::FilterMode::Linear,
                ..Default::default()
            })?,
        })
    }
}

impl EnvironmentPlaceholders {
    pub(super) fn new(gpu: &GpuDevice) -> Result<Self, GpuError> {
        let texture = |label, layers, usage| {
            gpu.create_texture(&acacia_gpu::api::TextureDescriptor {
                label: Some(label),
                size: acacia_gpu::api::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: layers,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: acacia_gpu::api::TextureDimension::D2,
                format: acacia_gpu::api::TextureFormat::Rgba8Unorm,
                usage,
                view_formats: &[],
            })
        };
        let cube = texture(
            "lighting_environment_cube_placeholder",
            6,
            acacia_gpu::TextureUsages::TEXTURE_BINDING | acacia_gpu::TextureUsages::COPY_DST,
        )?;
        gpu.write_texture(
            acacia_gpu::api::TexelCopyTextureInfo {
                texture: &cube,
                mip_level: 0,
                origin: acacia_gpu::Origin3d::default(),
                aspect: acacia_gpu::TextureAspect::All,
            },
            &[0; 24],
            acacia_gpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            acacia_gpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 6,
            },
        )?;
        let zero_confidence = cube.create_view(&acacia_gpu::api::TextureViewDescriptor {
            label: Some("lighting_zero_confidence"),
            dimension: Some(TextureViewDimension::D2),
            base_array_layer: 0,
            array_layer_count: Some(1),
            base_mip_level: 0,
            mip_level_count: Some(1),
            ..Default::default()
        });
        let flat = texture(
            "lighting_environment_lut_placeholder",
            1,
            acacia_gpu::TextureUsages::TEXTURE_BINDING,
        )?;
        Ok(Self {
            cube: view(&cube, TextureViewDimension::CubeArray),
            zero_confidence,
            flat: view(&flat, TextureViewDimension::D2),
            _cube: cube,
            _flat: flat,
            sampler: gpu.create_sampler(&acacia_gpu::api::SamplerDescriptor {
                label: Some("lighting_environment_placeholder_sampler"),
                mag_filter: acacia_gpu::api::FilterMode::Linear,
                min_filter: acacia_gpu::api::FilterMode::Linear,
                ..Default::default()
            })?,
        })
    }
}

pub(super) fn constant_texture(
    gpu: &GpuDevice,
    label: &'static str,
    format: acacia_gpu::api::TextureFormat,
    value: &[u8; 4],
) -> Result<Texture, GpuError> {
    let size = acacia_gpu::api::Extent3d {
        width: 1,
        height: 1,
        depth_or_array_layers: 1,
    };
    let texture = gpu.create_texture(&acacia_gpu::api::TextureDescriptor {
        label: Some(label),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: acacia_gpu::api::TextureDimension::D2,
        format,
        usage: acacia_gpu::api::TextureUsages::TEXTURE_BINDING
            | acacia_gpu::api::TextureUsages::COPY_DST,
        view_formats: &[],
    })?;
    gpu.write_texture(
        acacia_gpu::api::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: acacia_gpu::api::Origin3d { x: 0, y: 0, z: 0 },
            aspect: acacia_gpu::api::TextureAspect::All,
        },
        value,
        acacia_gpu::api::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        size,
    )?;
    Ok(texture)
}

fn depth_texture(gpu: &GpuDevice, label: &'static str, layers: u32) -> Result<Texture, GpuError> {
    gpu.create_texture(&acacia_gpu::api::TextureDescriptor {
        label: Some(label),
        size: acacia_gpu::api::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: layers,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: acacia_gpu::api::TextureDimension::D2,
        format: acacia_gpu::api::TextureFormat::Depth32Float,
        usage: acacia_gpu::api::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    })
}

pub(super) fn view(texture: &Texture, dimension: TextureViewDimension) -> TextureView {
    texture.create_view(&acacia_gpu::api::TextureViewDescriptor {
        label: Some("lighting_placeholder_view"),
        dimension: Some(dimension),
        ..Default::default()
    })
}
