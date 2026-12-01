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
            depth: gpu.create_sampler(&acacia_rhi::SamplerDescriptor {
                label: Some("shadow_depth_sampler".into()),
                ..Default::default()
            })?,
            comparison: gpu.create_sampler(&acacia_rhi::SamplerDescriptor {
                label: Some("shadow_comparison_sampler".into()),
                compare: Some(acacia_core::CompareFunction::LessEqual),
                mag_filter: acacia_core::FilterMode::Linear,
                min_filter: acacia_core::FilterMode::Linear,
                ..Default::default()
            })?,
        })
    }
}

impl EnvironmentPlaceholders {
    pub(super) fn new(gpu: &GpuDevice) -> Result<Self, GpuError> {
        let texture = |label, layers, usage| {
            gpu.create_texture(
                &acacia_rhi::TextureDescriptor::new(
                    acacia_rhi::Extent3d {
                        width: 1,
                        height: 1,
                        depth_or_array_layers: layers,
                    },
                    acacia_rhi::TextureDimension::D2,
                    acacia_rhi::TextureFormat::Rgba8Unorm,
                    usage,
                )
                .with_label(label),
            )
        };
        let cube = texture(
            "lighting_environment_cube_placeholder",
            6,
            acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::COPY_DST,
        )?;
        gpu.write_texture(
            acacia_gpu::api::TexelCopyTextureInfo {
                texture: &cube,
                mip_level: 0,
                origin: acacia_rhi::Origin3d::default(),
                aspect: acacia_rhi::TextureAspect::All,
            },
            &[0; 24],
            acacia_rhi::BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            acacia_rhi::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 6,
            },
        )?;
        let zero_confidence = cube.create_view(&acacia_rhi::TextureViewDescriptor {
            label: Some("lighting_zero_confidence".into()),
            dimension: Some(TextureViewDimension::D2),
            base_array_layer: 0,
            array_layer_count: Some(1),
            base_mip_level: 0,
            mip_level_count: Some(1),
            ..Default::default()
        });
        Ok(Self {
            cube: view(&cube, TextureViewDimension::CubeArray),
            zero_confidence,
            _cube: cube,
            sampler: gpu.create_sampler(&acacia_rhi::SamplerDescriptor {
                label: Some("lighting_environment_placeholder_sampler".into()),
                mag_filter: acacia_core::FilterMode::Linear,
                min_filter: acacia_core::FilterMode::Linear,
                ..Default::default()
            })?,
        })
    }
}

pub(super) fn constant_texture(
    gpu: &GpuDevice,
    label: &'static str,
    format: acacia_rhi::TextureFormat,
    dimension: acacia_rhi::TextureDimension,
    value: &[u8],
) -> Result<Texture, GpuError> {
    let bytes_per_row = u32::try_from(value.len())
        .map_err(|_| GpuError::Command("placeholder texel exceeds the row-size limit".into()))?;
    let size = acacia_rhi::Extent3d {
        width: 1,
        height: 1,
        depth_or_array_layers: 1,
    };
    let texture = gpu.create_texture(
        &acacia_rhi::TextureDescriptor::new(
            size,
            dimension,
            format,
            acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::COPY_DST,
        )
        .with_label(label),
    )?;
    gpu.write_texture(
        acacia_gpu::api::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: acacia_rhi::Origin3d { x: 0, y: 0, z: 0 },
            aspect: acacia_rhi::TextureAspect::All,
        },
        value,
        acacia_rhi::BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(bytes_per_row),
            rows_per_image: Some(1),
        },
        size,
    )?;
    Ok(texture)
}

fn depth_texture(gpu: &GpuDevice, label: &'static str, layers: u32) -> Result<Texture, GpuError> {
    gpu.create_texture(
        &acacia_rhi::TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: layers,
            },
            acacia_rhi::TextureDimension::D2,
            acacia_rhi::TextureFormat::Depth32Float,
            acacia_rhi::TextureUsages::TEXTURE_BINDING,
        )
        .with_label(label),
    )
}

pub(super) fn view(texture: &Texture, dimension: TextureViewDimension) -> TextureView {
    texture.create_view(&acacia_rhi::TextureViewDescriptor {
        label: Some("lighting_placeholder_view".into()),
        dimension: Some(dimension),
        ..Default::default()
    })
}
