use acacia_core::TextureColorSpace;
use acacia_gpu::{GpuDevice, GpuTextureId, TextureStore};
use acacia_image::{ImageFormat, Texture};

/// Upload a complete image asset in its intended sampling color space.
pub fn upload_image_texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    image: &Texture,
    color_space: TextureColorSpace,
) -> Option<GpuTextureId> {
    if !image.is_data_complete() {
        return None;
    }

    let texture_format = image_wgpu_format(image.format, color_space);
    let required_usages = acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::COPY_DST;
    if !gpu
        .texture_format_capabilities(texture_format)
        .is_some_and(|capabilities| capabilities.allowed_usages.contains(required_usages))
    {
        return None;
    }

    let label = format!("material_texture_{}x{}", image.width, image.height);
    let handle = textures.create(
        gpu,
        &acacia_rhi::TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width: image.width,
                height: image.height,
                depth_or_array_layers: 1,
            },
            acacia_rhi::TextureDimension::D2,
            texture_format,
            required_usages,
        )
        .with_label(&label)
        .with_mip_level_count(image.mip_count()),
    );

    for level in 0..image.mip_count() {
        let mip = image.mip_level(level)?;
        // Block-compressed mips smaller than a block (e.g. the 2x2 and 1x1
        // levels of a 32x32 BC7 chain) are stored as one full block; the copy
        // extent must be block-aligned or wgpu rejects it ("copy width is not a
        // multiple of block width"). For uncompressed formats this is a no-op.
        let (copy_width, copy_height) = image.format.physical_extent(mip.width, mip.height);
        if textures
            .write_mip(
                gpu,
                handle,
                level,
                mip.data,
                acacia_rhi::BufferDataLayout {
                    offset: 0,
                    bytes_per_row: Some(image.format.bytes_per_row(mip.width)),
                    rows_per_image: Some(image.format.rows_per_image(mip.height)),
                },
                acacia_rhi::Extent3d {
                    width: copy_width,
                    height: copy_height,
                    depth_or_array_layers: 1,
                },
            )
            .is_err()
        {
            let _ = textures.destroy(handle);
            return None;
        }
    }

    Some(handle)
}

pub(crate) fn image_wgpu_format(format: ImageFormat, color_space: TextureColorSpace) -> acacia_rhi::TextureFormat {
    match (format, color_space) {
        (ImageFormat::Rgba8, TextureColorSpace::Srgb) => acacia_rhi::TextureFormat::Rgba8UnormSrgb,
        (ImageFormat::Rgba8, TextureColorSpace::Linear) => acacia_rhi::TextureFormat::Rgba8Unorm,
        (ImageFormat::Bc7, TextureColorSpace::Srgb) => acacia_rhi::TextureFormat::Bc7RgbaUnormSrgb,
        (ImageFormat::Bc7, TextureColorSpace::Linear) => acacia_rhi::TextureFormat::Bc7RgbaUnorm,
        (ImageFormat::Astc4x4, TextureColorSpace::Srgb) => acacia_rhi::TextureFormat::Astc {
            block: acacia_rhi::AstcBlock::B4x4,
            channel: acacia_rhi::AstcChannel::UnormSrgb,
        },
        (ImageFormat::Astc4x4, TextureColorSpace::Linear) => acacia_rhi::TextureFormat::Astc {
            block: acacia_rhi::AstcBlock::B4x4,
            channel: acacia_rhi::AstcChannel::Unorm,
        },
        (ImageFormat::Etc2, TextureColorSpace::Srgb) => acacia_rhi::TextureFormat::Etc2Rgba8UnormSrgb,
        (ImageFormat::Etc2, TextureColorSpace::Linear) => acacia_rhi::TextureFormat::Etc2Rgba8Unorm,
    }
}
