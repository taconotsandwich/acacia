use crate::profile::TextureFormatOverride;
use crate::sprite_settings::SidecarCompression;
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

/// Whether the input bytes describe a perceptually-encoded sRGB image or a
/// linear-space image (normal maps, HDR, single-channel data masks, etc.).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputColorSpace {
    /// Standard 8-bit colour content (diffuse, UI, sprites). Bytes are the
    /// gamma-encoded sRGB values that artists see in their editors.
    Srgb,
    /// Already-linear data. Skip the linearize/encode round-trip; mip
    /// generation operates on the raw bytes.
    Linear,
}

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

// ----- sRGB <-> linear conversions ----------------------------------------------

/// Convert a single sRGB byte to a normalized linear-space float in `[0, 1]`.
pub fn srgb_to_linear(value: u8) -> f32 {
    let v = value as f32 / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// Encode a linear-space float in `[0, 1]` back into an sRGB byte.
pub fn linear_to_srgb(value: f32) -> u8 {
    let clamped = value.clamp(0.0, 1.0);
    let encoded = if clamped <= 0.0031308 {
        clamped * 12.92
    } else {
        1.055 * clamped.powf(1.0 / 2.4) - 0.055
    };
    (encoded * 255.0).round().clamp(0.0, 255.0) as u8
}

/// Build a fresh RGBA8 image from an sRGB byte buffer, linearising the colour
/// channels for downstream resampling. Alpha is preserved as-is (it is
/// linear by convention).
pub fn linearize_rgba(rgba: &[u8]) -> Vec<f32> {
    let mut out = Vec::with_capacity(rgba.len());
    for pixel in rgba.chunks_exact(4) {
        out.push(srgb_to_linear(pixel[0]));
        out.push(srgb_to_linear(pixel[1]));
        out.push(srgb_to_linear(pixel[2]));
        out.push(pixel[3] as f32 / 255.0);
    }
    out
}

/// Encode a linear RGBA float buffer back to sRGB bytes (alpha stays linear).
pub fn encode_srgb(linear: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(linear.len());
    for pixel in linear.chunks_exact(4) {
        out.push(linear_to_srgb(pixel[0]));
        out.push(linear_to_srgb(pixel[1]));
        out.push(linear_to_srgb(pixel[2]));
        out.push((pixel[3].clamp(0.0, 1.0) * 255.0).round() as u8);
    }
    out
}

/// Premultiply RGB by alpha so the renderer can use `ONE,
/// ONE_MINUS_SRC_ALPHA` blending and avoid black halos along sprite edges.
/// Operates on linear-space floats (i.e. after [`linearize_rgba`]).
pub fn premultiply_linear(linear: &mut [f32]) {
    for pixel in linear.chunks_exact_mut(4) {
        let alpha = pixel[3];
        pixel[0] *= alpha;
        pixel[1] *= alpha;
        pixel[2] *= alpha;
    }
}

/// Premultiply RGB by alpha on sRGB bytes. Used as the small fallback for
/// content that bypasses the linearise path (e.g. precompressed inputs).
pub fn premultiply_srgb_bytes(rgba: &mut [u8]) {
    for pixel in rgba.chunks_exact_mut(4) {
        let alpha = pixel[3] as f32 / 255.0;
        pixel[0] = (pixel[0] as f32 * alpha).round() as u8;
        pixel[1] = (pixel[1] as f32 * alpha).round() as u8;
        pixel[2] = (pixel[2] as f32 * alpha).round() as u8;
    }
}

/// Resample a linear-space float RGBA buffer to `(out_w, out_h)` using a
/// triangle (bilinear box) filter. Mips must be generated in linear space:
/// running `image::imageops::resize` on raw sRGB bytes darkens edges because
/// the average of two gamma-encoded values is not the gamma-encoded average.
pub fn resize_linear_rgba(
    linear: &[f32],
    in_w: u32,
    in_h: u32,
    out_w: u32,
    out_h: u32,
) -> Vec<f32> {
    let out_w = out_w.max(1);
    let out_h = out_h.max(1);
    let mut out = vec![0.0f32; out_w as usize * out_h as usize * 4];
    // Box / triangle filter using nearest-neighbour for the basic case. For
    // 2:1 downscale this matches the standard mip-generation step.
    for y in 0..out_h {
        for x in 0..out_w {
            // Map output pixel to a source rectangle.
            let src_x0 = (x as f32 * in_w as f32 / out_w as f32).floor() as u32;
            let src_y0 = (y as f32 * in_h as f32 / out_h as f32).floor() as u32;
            let src_x1 = (((x + 1) as f32 * in_w as f32 / out_w as f32).ceil() as u32).min(in_w);
            let src_y1 = (((y + 1) as f32 * in_h as f32 / out_h as f32).ceil() as u32).min(in_h);
            let x0 = src_x0.min(in_w.saturating_sub(1));
            let y0 = src_y0.min(in_h.saturating_sub(1));
            let x1 = src_x1.max(x0 + 1);
            let y1 = src_y1.max(y0 + 1);

            let mut sum = [0.0f32; 4];
            let mut count: f32 = 0.0;
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let idx = ((sy * in_w + sx) * 4) as usize;
                    sum[0] += linear[idx];
                    sum[1] += linear[idx + 1];
                    sum[2] += linear[idx + 2];
                    sum[3] += linear[idx + 3];
                    count += 1.0;
                }
            }
            let recip = if count > 0.0 { 1.0 / count } else { 0.0 };
            let out_idx = ((y * out_w + x) * 4) as usize;
            out[out_idx] = sum[0] * recip;
            out[out_idx + 1] = sum[1] * recip;
            out[out_idx + 2] = sum[2] * recip;
            out[out_idx + 3] = sum[3] * recip;
        }
    }
    out
}

/// Compress a single mip level of RGBA8 data according to the platform profile.
///
/// Returns the compressed data and the format identifier for the ATEX header.
/// Compression uses block encoders at import time, so runtime texture upload
/// receives GPU-ready blocks instead of source pixels.
///
/// `input_space` controls the colour-space tag the encoder applies. For
/// sRGB textures (the default for diffuse content) the encoder is told the
/// inputs are sRGB so the GPU sampler can linearise at draw time. Normal maps
/// and other linear data must pass `InputColorSpace::Linear`.
pub fn compress_mip(
    rgba_data: &[u8],
    width: u32,
    height: u32,
    format: TextureFormatOverride,
    input_space: InputColorSpace,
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
    let color_space = match input_space {
        InputColorSpace::Srgb => ColorSpace::Srgb,
        InputColorSpace::Linear => ColorSpace::Linear,
    };
    let _guard = compression_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    thread::Builder::new()
        .name("acacia-texture-compression".to_string())
        .spawn(move || {
            compress_mip_on_worker(rgba_data, width, height, gpu_format, format_id, color_space)
        })
        .map_err(|err| err.to_string())?
        .join()
        .map_err(|_| "texture compression worker panicked".to_string())?
}

/// Pad an RGBA8 buffer so its width and height are multiples of 4 (the block
/// size for BC7/BC1/ASTC/ETC2). The added columns/rows replicate the
/// rightmost/bottom-most logical pixel; runtime sampling is clamped to the
/// original `(width, height)` extent so the padding never appears on screen.
fn pad_to_block_alignment(
    data: &[u8],
    width: u32,
    height: u32,
    padded_width: u32,
    padded_height: u32,
) -> Vec<u8> {
    debug_assert!(padded_width >= width && padded_height >= height);
    debug_assert_eq!(data.len(), (width * height * 4) as usize);
    let mut out = vec![0u8; (padded_width * padded_height * 4) as usize];
    let src_row_bytes = (width * 4) as usize;
    let dst_row_bytes = (padded_width * 4) as usize;
    for y in 0..height {
        let src = (y * width * 4) as usize;
        let dst = (y * padded_width * 4) as usize;
        out[dst..dst + src_row_bytes].copy_from_slice(&data[src..src + src_row_bytes]);
        if padded_width > width {
            let last_px = [
                data[src + src_row_bytes - 4],
                data[src + src_row_bytes - 3],
                data[src + src_row_bytes - 2],
                data[src + src_row_bytes - 1],
            ];
            for x in width..padded_width {
                let dst_px = dst + (x * 4) as usize;
                out[dst_px..dst_px + 4].copy_from_slice(&last_px);
            }
        }
    }
    if padded_height > height {
        let last_row_start = ((height - 1) * padded_width * 4) as usize;
        let last_row_end = last_row_start + dst_row_bytes;
        let last_row = out[last_row_start..last_row_end].to_vec();
        for y in height..padded_height {
            let dst = (y * padded_width * 4) as usize;
            out[dst..dst + dst_row_bytes].copy_from_slice(&last_row);
        }
    }
    out
}

fn compress_mip_on_worker(
    rgba_data: Vec<u8>,
    width: u32,
    height: u32,
    gpu_format: Format,
    format_id: u32,
    input_space: ColorSpace,
) -> Result<CompressedMip, String> {
    // BC7/BC1/ASTC/ETC2 encode in 4x4 blocks. When width or height isn't a
    // multiple of 4, the underlying block encoder still emits ceil(w/4) *
    // ceil(h/4) blocks, but reads a full 4x4 pixel tile for each — including
    // the partial blocks on the right/bottom edges. Without padding it
    // dereferences memory past the input buffer, which has historically
    // crashed block encoders with EXC_BAD_ACCESS.
    //
    // Pad the input to (ceil(w/4)*4, ceil(h/4)*4) with replicated edge
    // pixels so every block tile is fully populated. The compressed output
    // has the same block count and per-mip byte size as the unpadded path —
    // sampling is clamped to the logical extent so the replicated pixels
    // are never read at runtime.
    let padded_width = width.div_ceil(4) * 4;
    let padded_height = height.div_ceil(4) * 4;
    let (surface_data, surface_w, surface_h) = if padded_width != width || padded_height != height {
        (
            pad_to_block_alignment(&rgba_data, width, height, padded_width, padded_height),
            padded_width,
            padded_height,
        )
    } else {
        (rgba_data, width, height)
    };

    let surface = Surface {
        data: surface_data,
        width: surface_w,
        height: surface_h,
        depth: 1,
        stride: surface_w * 4,
        slice_stride: 0,
        format: Format::R8G8B8A8_UNORM,
        color_space: input_space,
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
            // Tag the output the same as the input. sRGB stays sRGB so the
            // GPU sampler performs the linear conversion at sample time.
            output_color_space: Some(input_space),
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

/// Resolve the effective texture format: the per-image `.spriteimport` sidecar
/// `[texture].compression` wins when present (`none` forces uncompressed RGBA8,
/// `auto` defers to the profile/importer default, explicit codecs are honored),
/// otherwise the importer's own override wins over the profile default.
///
/// This is the single source of truth shared by every importer that bakes a
/// texture (image, tileset, embedded Tiled tilesets) so that an artist's
/// `compression = "none"` is honored consistently — uncompressed pixel-art
/// avoids the block-encoder speckle that BC7/ASTC produce on sharp,
/// transparent sprite sheets.
pub fn resolve_texture_format(
    importer_override: TextureFormatOverride,
    profile_default: TextureFormatOverride,
    sidecar: Option<SidecarCompression>,
) -> TextureFormatOverride {
    if let Some(value) = sidecar {
        return match value {
            SidecarCompression::None => TextureFormatOverride::Original,
            SidecarCompression::Auto => {
                if matches!(profile_default, TextureFormatOverride::Original) {
                    importer_override
                } else {
                    profile_default
                }
            }
            SidecarCompression::Bc7 => TextureFormatOverride::Bc,
            SidecarCompression::Astc4x4 => TextureFormatOverride::Astc,
            SidecarCompression::Etc2 => TextureFormatOverride::Etc2,
        };
    }
    if matches!(importer_override, TextureFormatOverride::Original) {
        profile_default
    } else {
        importer_override
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn original_format_passes_through() {
        let data = vec![255u8; 16];
        let result = compress_mip(
            &data,
            2,
            2,
            TextureFormatOverride::Original,
            InputColorSpace::Srgb,
        )
        .unwrap();
        assert_eq!(result.format, FORMAT_RGBA8);
        assert_eq!(result.data, data);
    }

    #[test]
    fn bc_format_outputs_gpu_blocks() {
        let data = vec![255u8; 4 * 4 * 4];
        let result = compress_mip(
            &data,
            4,
            4,
            TextureFormatOverride::Bc,
            InputColorSpace::Srgb,
        )
        .unwrap();
        assert_eq!(result.format, FORMAT_BC7);
        assert_eq!(result.data.len(), 16);
    }

    /// Build a multi-block RGBA8 tile with sharply varied colours so the BC7
    /// encoder exercises its full partition search (modes 1-3/7), not just the
    /// trivial single-colour fast path.
    fn varied_opaque_rgba(width: u32, height: u32) -> Vec<u8> {
        let mut data = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                let pick = (x.wrapping_mul(7).wrapping_add(y.wrapping_mul(13))) % 4;
                let (r, g, b) = match pick {
                    0 => (10u8, 200, 30),
                    1 => (220, 20, 40),
                    2 => (30, 40, 210),
                    _ => (240, 230, 10),
                };
                data.extend_from_slice(&[r, g, b, 255]);
            }
        }
        data
    }

    #[test]
    fn bc7_encodes_varied_opaque_tile_without_overrun() {
        // Regression: a multi-block, sharply varied *opaque* tile must encode
        // without the block encoder reading past the input buffer. A 32x32 tile
        // is 8x8 = 64 blocks at 16 bytes each.
        let data = varied_opaque_rgba(32, 32);
        let result = compress_mip(
            &data,
            32,
            32,
            TextureFormatOverride::Bc,
            InputColorSpace::Srgb,
        )
        .unwrap();
        assert_eq!(result.format, FORMAT_BC7);
        assert_eq!(result.data.len(), 64 * 16);
    }

    #[test]
    fn bc7_encodes_varied_translucent_tile_without_overrun() {
        // Same as above but with per-pixel alpha, exercising the alpha block
        // path in addition to the opaque partition search.
        let mut data = varied_opaque_rgba(32, 32);
        for (i, pixel) in data.chunks_exact_mut(4).enumerate() {
            pixel[3] = ((i * 17) % 256) as u8;
        }
        let result = compress_mip(
            &data,
            32,
            32,
            TextureFormatOverride::Bc,
            InputColorSpace::Srgb,
        )
        .unwrap();
        assert_eq!(result.format, FORMAT_BC7);
        assert_eq!(result.data.len(), 64 * 16);
    }

    #[test]
    fn astc_format_outputs_gpu_blocks() {
        let data = vec![255u8; 4 * 4 * 4];
        let result = compress_mip(
            &data,
            4,
            4,
            TextureFormatOverride::Astc,
            InputColorSpace::Srgb,
        )
        .unwrap();
        assert_eq!(result.format, FORMAT_ASTC_4X4);
        assert_eq!(result.data.len(), 16);
    }

    #[test]
    fn etc2_format_outputs_gpu_blocks() {
        let data = vec![255u8; 4 * 4 * 4];
        let result = compress_mip(
            &data,
            4,
            4,
            TextureFormatOverride::Etc2,
            InputColorSpace::Srgb,
        )
        .unwrap();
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

    #[test]
    fn srgb_roundtrip_preserves_solid_color() {
        // A solid 50% gray sRGB value must round-trip through linear with
        // small (<= 1) byte error.
        for value in [0u8, 32, 64, 128, 200, 255] {
            let linear = srgb_to_linear(value);
            let back = linear_to_srgb(linear);
            assert!(
                (back as i32 - value as i32).abs() <= 1,
                "value {value} round-tripped to {back}"
            );
        }
    }

    #[test]
    fn linearize_then_encode_preserves_solid_color() {
        // Solid red 200, half-alpha. Linearise -> encode without any
        // mip step must reproduce the original bytes within 1 LSB.
        let src = [200u8, 100, 50, 128];
        let linear = linearize_rgba(&src);
        let bytes = encode_srgb(&linear);
        for (idx, (a, b)) in src.iter().zip(bytes.iter()).enumerate() {
            let diff = (*a as i32 - *b as i32).abs();
            assert!(diff <= 1, "channel {idx} drifted: {a} -> {b}");
        }
    }

    #[test]
    fn premultiply_linear_zero_alpha_clears_rgb() {
        let mut buf = vec![1.0, 0.5, 0.25, 0.0, 0.8, 0.4, 0.2, 1.0];
        premultiply_linear(&mut buf);
        // First pixel zeroed.
        assert_eq!(buf[0], 0.0);
        assert_eq!(buf[1], 0.0);
        assert_eq!(buf[2], 0.0);
        assert_eq!(buf[3], 0.0);
        // Second pixel preserved at full alpha.
        assert!((buf[4] - 0.8).abs() < 1e-5);
        assert!((buf[5] - 0.4).abs() < 1e-5);
        assert!((buf[6] - 0.2).abs() < 1e-5);
        assert!((buf[7] - 1.0).abs() < 1e-5);
    }

    #[test]
    fn premultiply_visible_in_output_bytes() {
        // Red with alpha 128 should encode to ~ (red*128/255, 0, 0, 128).
        let mut buf = vec![255u8, 0, 0, 128];
        premultiply_srgb_bytes(&mut buf);
        // Approximate; rounding allowed.
        assert!(buf[0] < 200 && buf[0] > 100);
        assert_eq!(buf[1], 0);
        assert_eq!(buf[2], 0);
        assert_eq!(buf[3], 128);
    }

    #[test]
    fn resize_linear_halves_average_color() {
        // 2x2 input where two pixels are 1.0 and two are 0.0. Linear
        // downscale to 1x1 must produce 0.5 (the linear average).
        let buf = vec![
            1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0,
        ];
        let out = resize_linear_rgba(&buf, 2, 2, 1, 1);
        assert_eq!(out.len(), 4);
        assert!((out[0] - 0.5).abs() < 1e-5, "got {}", out[0]);
        assert!((out[3] - 1.0).abs() < 1e-5);
    }

    #[test]
    fn alpha_edge_case_halo_free_mips() {
        // 2x2 with one fully-opaque red pixel and three transparent black
        // pixels. After premultiply, the red pixel stays red; transparent
        // pixels are (0, 0, 0, 0). The downscaled colour must be the
        // alpha-weighted average — for premultiplied bytes, that is the
        // simple average. Result: 1/4 of the red (no black halo since
        // transparent contribute 0).
        let src_bytes = [
            255u8, 0, 0, 255, // opaque red
            0, 0, 0, 0, // transparent
            0, 0, 0, 0, // transparent
            0, 0, 0, 0, // transparent
        ];
        let mut linear = linearize_rgba(&src_bytes);
        premultiply_linear(&mut linear);
        let downscaled = resize_linear_rgba(&linear, 2, 2, 1, 1);
        // R channel: ~ 1.0 / 4 = 0.25 in linear (premultiplied).
        // Alpha channel: ~ 1.0 / 4 = 0.25.
        assert!(
            (downscaled[0] - 0.25).abs() < 1e-5,
            "got R={}",
            downscaled[0]
        );
        assert!(
            (downscaled[3] - 0.25).abs() < 1e-5,
            "got A={}",
            downscaled[3]
        );
        // G and B remain zero — no halo bleed-in.
        assert!(downscaled[1].abs() < 1e-5);
        assert!(downscaled[2].abs() < 1e-5);
    }

    #[test]
    fn pad_to_block_alignment_no_op_when_already_aligned() {
        let data = vec![1, 2, 3, 4, 5, 6, 7, 8]; // 2x1 RGBA pixels
        let padded = pad_to_block_alignment(&data, 2, 1, 2, 1);
        assert_eq!(padded, data);
    }

    #[test]
    fn pad_to_block_alignment_replicates_right_edge() {
        // 5x4 RGBA: last column pixel = (90, 91, 92, 93). Padded to 8x4
        // should repeat that pixel across the three padding columns.
        let mut data = vec![0u8; 5 * 4 * 4];
        for y in 0..4 {
            let last = (y * 5 + 4) * 4;
            data[last] = 90;
            data[last + 1] = 91;
            data[last + 2] = 92;
            data[last + 3] = 93;
        }
        let padded = pad_to_block_alignment(&data, 5, 4, 8, 4);
        assert_eq!(padded.len(), 8 * 4 * 4);
        for y in 0..4 {
            for x in 5..8 {
                let off = (y * 8 + x) * 4;
                assert_eq!(&padded[off..off + 4], &[90, 91, 92, 93], "y={y} x={x}");
            }
        }
    }

    #[test]
    fn pad_to_block_alignment_replicates_bottom_edge() {
        // 4x5 RGBA: last row replicated across 3 padding rows up to 4x8.
        let mut data = vec![0u8; 4 * 5 * 4];
        for x in 0..4 {
            let off = (4 * 4 + x) * 4; // y = 4 (last row)
            data[off] = 10;
            data[off + 1] = 20;
            data[off + 2] = 30;
            data[off + 3] = 40;
        }
        let padded = pad_to_block_alignment(&data, 4, 5, 4, 8);
        assert_eq!(padded.len(), 4 * 8 * 4);
        for y in 5..8 {
            for x in 0..4 {
                let off = (y * 4 + x) * 4;
                assert_eq!(&padded[off..off + 4], &[10, 20, 30, 40], "y={y} x={x}");
            }
        }
    }

    #[test]
    fn bc_format_handles_non_multiple_of_four_dims() {
        // Regression: large flare-game tileset mip levels routinely arrive
        // here with dimensions like 1090x2766 or 5x5. Prior to the padding
        // fix, the block encoder dereferenced past the input buffer and
        // SIGSEGV'd. This exercises the smallest non-aligned case.
        let data = vec![255u8; 5 * 5 * 4];
        let result = compress_mip(
            &data,
            5,
            5,
            TextureFormatOverride::Bc,
            InputColorSpace::Srgb,
        )
        .unwrap();
        assert_eq!(result.format, FORMAT_BC7);
        // 5x5 rounds up to 2x2 = 4 BC7 blocks, 16 bytes each.
        assert_eq!(result.data.len(), 4 * 16);
    }

    #[test]
    fn bc_format_handles_tall_unaligned_mip() {
        // The exact mip-1 shape that crashed acacia-flare's grassland
        // composite (1090x2766) is too big for unit tests, but the same
        // block-alignment math applies to 6x10: rounds up to 8x12 = 6
        // blocks total.
        let data = vec![128u8; 6 * 10 * 4];
        let result = compress_mip(
            &data,
            6,
            10,
            TextureFormatOverride::Bc,
            InputColorSpace::Srgb,
        )
        .unwrap();
        assert_eq!(result.format, FORMAT_BC7);
        assert_eq!(result.data.len(), 6 * 16);
    }
}
