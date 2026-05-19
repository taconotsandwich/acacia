use crate::profile::TextureFormatOverride;
use ctt::encoders::Encoder;
use ctt::{
    AlphaMode, ColorSpace, Container, ConvertSettings, Format, Image, PipelineOutput, Surface,
    TargetFormat, TextureKind,
};
use std::sync::{Mutex, OnceLock};
use std::thread;

/// GPU texture format identifiers stored in the ATEX header.
pub const FORMAT_RGBA8: u32 = acacia_image::ImageFormat::Rgba8.stable_id();
pub const FORMAT_BC7: u32 = acacia_image::ImageFormat::Bc7.stable_id();
pub const FORMAT_ASTC_4X4: u32 = acacia_image::ImageFormat::Astc4x4.stable_id();
pub const FORMAT_ETC2: u32 = acacia_image::ImageFormat::Etc2.stable_id();

/// Compressed texture output from the compression pipeline.
pub struct CompressedMip {
    pub data: Vec<u8>,
    pub format: u32,
}

fn target_format(format: TextureFormatOverride) -> Option<(u32, Format)> {
    match format {
        TextureFormatOverride::Original => None,
        TextureFormatOverride::Bc => Some((FORMAT_BC7, Format::BC7_UNORM_BLOCK)),
        TextureFormatOverride::Astc => Some((FORMAT_ASTC_4X4, Format::ASTC_4x4_UNORM_BLOCK)),
        TextureFormatOverride::Etc2 => Some((FORMAT_ETC2, Format::ETC2_R8G8B8A8_UNORM_BLOCK)),
    }
}

fn compression_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

/// Compress a single mip level of RGBA8 data according to the platform profile.
///
/// Returns the compressed data and the format identifier for the ATEX header.
/// Compression uses block encoders at import time, so runtime texture upload
/// receives GPU-ready blocks instead of source pixels.
pub fn compress_mip(
    rgba_data: &[u8],
    width: u32,
    height: u32,
    format: TextureFormatOverride,
) -> Result<CompressedMip, String> {
    if width == 0 || height == 0 {
        return Err("texture mip dimensions must be non-zero".to_string());
    }
    let expected_len = width as usize * height as usize * 4;
    if rgba_data.len() != expected_len {
        return Err(format!(
            "rgba mip data length must be {expected_len} bytes, got {}",
            rgba_data.len()
        ));
    }

    let Some((format_id, gpu_format)) = target_format(format) else {
        return Ok(CompressedMip {
            data: rgba_data.to_vec(),
            format: FORMAT_RGBA8,
        });
    };

    let rgba_data = rgba_data.to_vec();
    let _guard = compression_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    thread::Builder::new()
        .name("acacia-texture-compression".to_string())
        .spawn(move || compress_mip_on_worker(rgba_data, width, height, gpu_format, format_id))
        .map_err(|err| err.to_string())?
        .join()
        .map_err(|_| "texture compression worker panicked".to_string())?
}

fn compress_mip_on_worker(
    rgba_data: Vec<u8>,
    width: u32,
    height: u32,
    gpu_format: Format,
    format_id: u32,
) -> Result<CompressedMip, String> {
    let surface = Surface {
        data: rgba_data,
        width,
        height,
        depth: 1,
        stride: width * 4,
        slice_stride: 0,
        format: Format::R8G8B8A8_UNORM,
        color_space: ColorSpace::Srgb,
        alpha: AlphaMode::Straight,
    };
    let image = Image {
        surfaces: vec![vec![surface]],
        kind: TextureKind::Texture2D,
    };

    let output = ctt::convert(
        image,
        ConvertSettings {
            format: Some(TargetFormat::Compressed {
                format: gpu_format,
                encoder: Encoder::Auto,
            }),
            container: Container::Raw,
            output_color_space: Some(ColorSpace::Linear),
            ..Default::default()
        },
    )
    .map_err(|err| err.to_string())?;

    let PipelineOutput::Raw(mut image) = output else {
        return Err("texture compression returned encoded container output".to_string());
    };
    let mut layer = image
        .surfaces
        .pop()
        .ok_or_else(|| "texture compression returned no layers".to_string())?;
    let surface = layer
        .pop()
        .ok_or_else(|| "texture compression returned no mip levels".to_string())?;

    Ok(CompressedMip {
        data: surface.data,
        format: format_id,
    })
}

pub fn compression_block_size(format: u32) -> Option<(u32, u32, u32)> {
    match format {
        FORMAT_RGBA8 => Some((1, 1, 4)),
        FORMAT_BC7 | FORMAT_ASTC_4X4 | FORMAT_ETC2 => Some((4, 4, 16)),
        _ => None,
    }
}

/// Resolve which texture format to use for a given profile name.
pub fn format_for_profile(profile_name: &str) -> TextureFormatOverride {
    match profile_name {
        "desktop" | "windows" | "linux" | "macos" => TextureFormatOverride::Bc,
        "mobile" | "android" | "ios" => TextureFormatOverride::Astc,
        "web" => TextureFormatOverride::Etc2,
        _ => TextureFormatOverride::Original,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn original_format_passes_through() {
        let data = vec![255u8; 16];
        let result = compress_mip(&data, 2, 2, TextureFormatOverride::Original).unwrap();
        assert_eq!(result.format, FORMAT_RGBA8);
        assert_eq!(result.data, data);
    }

    #[test]
    fn bc_format_outputs_gpu_blocks() {
        let data = vec![255u8; 4 * 4 * 4];
        let result = compress_mip(&data, 4, 4, TextureFormatOverride::Bc).unwrap();
        assert_eq!(result.format, FORMAT_BC7);
        assert_eq!(result.data.len(), 16);
    }

    #[test]
    fn astc_format_outputs_gpu_blocks() {
        let data = vec![255u8; 4 * 4 * 4];
        let result = compress_mip(&data, 4, 4, TextureFormatOverride::Astc).unwrap();
        assert_eq!(result.format, FORMAT_ASTC_4X4);
        assert_eq!(result.data.len(), 16);
    }

    #[test]
    fn etc2_format_outputs_gpu_blocks() {
        let data = vec![255u8; 4 * 4 * 4];
        let result = compress_mip(&data, 4, 4, TextureFormatOverride::Etc2).unwrap();
        assert_eq!(result.format, FORMAT_ETC2);
        assert_eq!(result.data.len(), 16);
    }

    #[test]
    fn format_for_profile_desktop_returns_bc() {
        assert_eq!(format_for_profile("desktop"), TextureFormatOverride::Bc);
    }

    #[test]
    fn format_for_profile_mobile_returns_astc() {
        assert_eq!(format_for_profile("mobile"), TextureFormatOverride::Astc);
    }

    #[test]
    fn format_for_profile_web_returns_etc2() {
        assert_eq!(format_for_profile("web"), TextureFormatOverride::Etc2);
    }

    #[test]
    fn format_for_profile_unknown_returns_original() {
        assert_eq!(
            format_for_profile("unknown"),
            TextureFormatOverride::Original
        );
    }
}
