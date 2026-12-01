//! Shared mip-chain GPU upload and color-space format mapping for [`Texture`].

use acacia_core::TextureColorSpace;
use acacia_gpu::{GpuDevice, GpuTextureId, TextureStore};
use acacia_image::{ImageFormat, Texture};

/// Map a CPU [`ImageFormat`] and intended sampling [`TextureColorSpace`] to an RHI texture format.
pub fn image_texture_format(format: ImageFormat, color_space: TextureColorSpace) -> acacia_rhi::TextureFormat {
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

/// Round mip dimensions up to the nearest block boundary for `Queue::write_texture`.
pub fn block_aligned_copy_extent(format: ImageFormat, mip_w: u32, mip_h: u32) -> acacia_rhi::Extent3d {
    let (width, height) = format.physical_extent(mip_w, mip_h);
    acacia_rhi::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    }
}

/// Upload a complete 2D [`Texture`] mip chain to [`TextureStore`].
pub fn upload_image_texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    image: &Texture,
    color_space: TextureColorSpace,
    label_prefix: &str,
) -> Option<GpuTextureId> {
    if !image.is_data_complete() {
        return None;
    }

    let texture_format = image_texture_format(image.format, color_space);
    let required_usages = acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::COPY_DST;
    if !gpu
        .texture_format_capabilities(texture_format)
        .is_some_and(|capabilities| capabilities.allowed_usages.contains(required_usages))
    {
        return None;
    }

    let label = format!("{label_prefix}_{}x{}", image.width, image.height);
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
        let Some(mip) = image.mip_level(level) else {
            let _ = textures.destroy(handle);
            return None;
        };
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
                block_aligned_copy_extent(image.format, mip.width, mip.height),
            )
            .is_err()
        {
            let _ = textures.destroy(handle);
            return None;
        }
    }

    Some(handle)
}

#[cfg(test)]
#[path = "tests/texture_upload.rs"]
mod tests;
