//! Shared mip-chain GPU upload and color-space format mapping for [`Texture`].

use acacia_core::TextureColorSpace;
use acacia_gpu::api::{TexelCopyTextureInfo, Texture as ApiTexture, TextureView as ApiTextureView};
use acacia_gpu::{GpuDevice, GpuError, GpuTextureId, TextureStore};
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

fn prepare_upload_descriptor(
    gpu: &GpuDevice,
    image: &Texture,
    color_space: TextureColorSpace,
    label: &str,
) -> Option<acacia_rhi::TextureDescriptor> {
    if !acacia_image::engine::texture_is_data_complete(image) {
        return None;
    }

    let texture_format = image_texture_format(acacia_image::engine::texture_format(image), color_space);
    let required_usages = acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::COPY_DST;
    if !gpu
        .texture_format_capabilities(texture_format)
        .is_some_and(|capabilities| capabilities.allowed_usages.contains(required_usages))
    {
        return None;
    }

    Some(
        acacia_rhi::TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width: image.width(),
                height: image.height(),
                depth_or_array_layers: 1,
            },
            acacia_rhi::TextureDimension::D2,
            texture_format,
            required_usages,
        )
        .with_label(label)
        .with_mip_level_count(image.mip_level_count()),
    )
}

fn mip_write_layout_and_extent(
    format: ImageFormat,
    mip_width: u32,
    mip_height: u32,
) -> (acacia_rhi::BufferDataLayout, acacia_rhi::Extent3d) {
    (
        acacia_rhi::BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(format.bytes_per_row(mip_width)),
            rows_per_image: Some(format.rows_per_image(mip_height)),
        },
        block_aligned_copy_extent(format, mip_width, mip_height),
    )
}

/// Upload a complete 2D [`Texture`] mip chain to [`TextureStore`].
pub fn upload_image_texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    image: &Texture,
    color_space: TextureColorSpace,
    label_prefix: &str,
) -> Option<GpuTextureId> {
    let label = format!("{label_prefix}_{}x{}", image.width(), image.height());
    let descriptor = prepare_upload_descriptor(gpu, image, color_space, &label)?;
    let handle = textures.create(gpu, &descriptor);

    for level in 0..image.mip_level_count() {
        let Some(mip) = acacia_image::engine::texture_mip_level(image, level) else {
            let _ = textures.destroy(handle);
            return None;
        };
        let (layout, extent) =
            mip_write_layout_and_extent(acacia_image::engine::texture_format(image), mip.width, mip.height);
        if textures
            .write_mip(gpu, handle, level, mip.data, layout, extent)
            .is_err()
        {
            let _ = textures.destroy(handle);
            return None;
        }
    }

    Some(handle)
}

/// Upload a complete 2D [`Texture`] mip chain as an owned GPU texture and view.
pub fn upload_owned_image_texture(
    gpu: &GpuDevice,
    label: &str,
    image: &Texture,
    color_space: TextureColorSpace,
) -> Result<Option<(ApiTexture, ApiTextureView)>, GpuError> {
    let Some(descriptor) = prepare_upload_descriptor(gpu, image, color_space, label) else {
        return Ok(None);
    };
    let texture = gpu.create_texture(&descriptor)?;
    for level in 0..image.mip_level_count() {
        let Some(mip) = acacia_image::engine::texture_mip_level(image, level) else {
            return Ok(None);
        };
        let (layout, extent) =
            mip_write_layout_and_extent(acacia_image::engine::texture_format(image), mip.width, mip.height);
        gpu.write_texture(
            TexelCopyTextureInfo {
                texture: &texture,
                mip_level: level,
                origin: acacia_rhi::Origin3d::default(),
                aspect: acacia_rhi::TextureAspect::All,
            },
            mip.data,
            layout,
            extent,
        )?;
    }
    let view = texture.create_view(&acacia_rhi::TextureViewDescriptor::default());
    Ok(Some((texture, view)))
}

/// Create a 2D RGBA8 GPU texture and default view suitable for sampling and
/// repeated CPU uploads in `color_space`.
pub fn create_rgba8_texture(
    gpu: &GpuDevice,
    label: &str,
    width: u32,
    height: u32,
    color_space: TextureColorSpace,
) -> Result<(ApiTexture, ApiTextureView), GpuError> {
    let descriptor = acacia_rhi::TextureDescriptor::new(
        acacia_rhi::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        acacia_rhi::TextureDimension::D2,
        image_texture_format(ImageFormat::Rgba8, color_space),
        acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::COPY_DST,
    )
    .with_label(label);
    let texture = gpu.create_texture(&descriptor)?;
    let view = texture.create_view(&acacia_rhi::TextureViewDescriptor::default());
    Ok((texture, view))
}

/// Upload tightly packed RGBA8 pixels into mip 0 of `texture`.
pub fn write_rgba8_texture(
    gpu: &GpuDevice,
    texture: &ApiTexture,
    width: u32,
    height: u32,
    pixels: &[u8],
) -> Result<(), GpuError> {
    let (layout, extent) = mip_write_layout_and_extent(ImageFormat::Rgba8, width, height);
    gpu.write_texture(
        TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: acacia_rhi::Origin3d::default(),
            aspect: acacia_rhi::TextureAspect::All,
        },
        pixels,
        layout,
        extent,
    )?;
    Ok(())
}

#[cfg(test)]
#[path = "tests/texture_upload.rs"]
mod tests;
