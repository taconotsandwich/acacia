use acacia_gpu::{GpuDevice, TextureHandle, TextureStore};
use acacia_image::{ImageFormat, Texture};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UploadColorSpace {
    Srgb,
    Linear,
}

/// Upload a complete image asset in its intended sampling color space.
pub fn upload_image_texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    image: &Texture,
    color_space: UploadColorSpace,
) -> Option<TextureHandle> {
    if !image.is_data_complete() {
        return None;
    }

    let texture_format = image_wgpu_format(image.format, color_space);
    let required_usages =
        acacia_gpu::api::TextureUsages::TEXTURE_BINDING | acacia_gpu::api::TextureUsages::COPY_DST;
    if !gpu
        .texture_format_capabilities(texture_format)
        .is_some_and(|capabilities| capabilities.allowed_usages.contains(required_usages))
    {
        return None;
    }

    let label = format!("material_texture_{}x{}", image.width, image.height);
    let handle = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: &label,
            size: acacia_gpu::api::Extent3d {
                width: image.width,
                height: image.height,
                depth_or_array_layers: 1,
            },
            format: texture_format,
            usage: required_usages,
            mip_level_count: image.mip_count(),
            sample_count: 1,
            dimension: acacia_gpu::api::TextureDimension::D2,
        },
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
                acacia_gpu::api::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(image.format.bytes_per_row(mip.width)),
                    rows_per_image: Some(image.format.rows_per_image(mip.height)),
                },
                acacia_gpu::api::Extent3d {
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

pub(crate) fn image_wgpu_format(
    format: ImageFormat,
    color_space: UploadColorSpace,
) -> acacia_gpu::api::TextureFormat {
    match (format, color_space) {
        (ImageFormat::Rgba8, UploadColorSpace::Srgb) => {
            acacia_gpu::api::TextureFormat::Rgba8UnormSrgb
        }
        (ImageFormat::Rgba8, UploadColorSpace::Linear) => {
            acacia_gpu::api::TextureFormat::Rgba8Unorm
        }
        (ImageFormat::Bc7, UploadColorSpace::Srgb) => {
            acacia_gpu::api::TextureFormat::Bc7RgbaUnormSrgb
        }
        (ImageFormat::Bc7, UploadColorSpace::Linear) => {
            acacia_gpu::api::TextureFormat::Bc7RgbaUnorm
        }
        (ImageFormat::Astc4x4, UploadColorSpace::Srgb) => acacia_gpu::api::TextureFormat::Astc {
            block: acacia_gpu::api::AstcBlock::B4x4,
            channel: acacia_gpu::api::AstcChannel::UnormSrgb,
        },
        (ImageFormat::Astc4x4, UploadColorSpace::Linear) => acacia_gpu::api::TextureFormat::Astc {
            block: acacia_gpu::api::AstcBlock::B4x4,
            channel: acacia_gpu::api::AstcChannel::Unorm,
        },
        (ImageFormat::Etc2, UploadColorSpace::Srgb) => {
            acacia_gpu::api::TextureFormat::Etc2Rgba8UnormSrgb
        }
        (ImageFormat::Etc2, UploadColorSpace::Linear) => {
            acacia_gpu::api::TextureFormat::Etc2Rgba8Unorm
        }
    }
}
