use crate::sprite_settings::TextureCompression;
use acacia_asset::{ImportTarget, TextureFormatOverride};
use ctt::encoders::Encoder;
use ctt::{
    AlphaMode, ColorSpace, Container, ConvertSettings, Format, FormatDesc, FormatExt, Image,
    PipelineOutput, Surface, TargetFormat, TextureKind,
};
use std::sync::{Mutex, OnceLock};
use std::thread;

/// GPU texture format identifiers stored in the ATEX header.
pub const FORMAT_RGBA8: u32 = acacia_image::ImageFormat::Rgba8.stable_id();
pub const FORMAT_BC7: u32 = acacia_image::ImageFormat::Bc7.stable_id();
pub const FORMAT_ASTC_4X4: u32 = acacia_image::ImageFormat::Astc4x4.stable_id();
pub const FORMAT_ETC2: u32 = acacia_image::ImageFormat::Etc2.stable_id();

/// Magic and version tag of the ATEX texture container the import pipeline
/// writes for every baked texture.
pub use acacia_image::{ATEX_MAGIC, ATEX_V1};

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
    for pixel in rgba.as_chunks::<4>().0 {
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
    for pixel in linear.as_chunks::<4>().0 {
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
    for pixel in linear.as_chunks_mut::<4>().0 {
        let alpha = pixel[3];
        pixel[0] *= alpha;
        pixel[1] *= alpha;
        pixel[2] *= alpha;
    }
}

/// Premultiply RGB by alpha on sRGB bytes for precompressed inputs that use
/// the byte-domain path instead of linear-space processing.
pub fn premultiply_srgb_bytes(rgba: &mut [u8]) {
    for pixel in rgba.as_chunks_mut::<4>().0 {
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

/// Resample straight-alpha linear RGBA like [`resize_linear_rgba`], with each
/// texel's colour weighted by its alpha: a covered texel keeps its colour
/// beside transparent ones, and texels nothing covers come out transparent
/// black.
fn resize_straight_linear_rgba(
    linear: &[f32],
    in_w: u32,
    in_h: u32,
    out_w: u32,
    out_h: u32,
) -> Vec<f32> {
    let mut weighted = linear.to_vec();
    premultiply_linear(&mut weighted);
    let mut out = resize_linear_rgba(&weighted, in_w, in_h, out_w, out_h);
    let (pixels, _) = out.as_chunks_mut::<4>();
    for [red, green, blue, alpha] in pixels {
        let unweight = if *alpha > 0.0 { alpha.recip() } else { 0.0 };
        *red *= unweight;
        *green *= unweight;
        *blue *= unweight;
    }
    out
}

/// Compress a single mip level of RGBA8 data according to the import target.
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
    };
    let image = Image {
        surfaces: vec![vec![surface]],
        kind: TextureKind::Texture2D,
        desc: FormatDesc {
            format: Format::R8G8B8A8_UNORM.with_color_space(input_space),
            color_space: input_space,
            alpha: AlphaMode::Straight,
        },
    };

    let output = ctt::convert(
        image.to_ref(),
        ConvertSettings {
            format: Some(TargetFormat::Compressed {
                format: gpu_format.with_color_space(input_space),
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

/// The format a texture whose base level is `width` x `height` is stored in. A
/// GPU creates a block-compressed texture only when its base extent is whole
/// blocks, so `format` applies to such an extent and any other extent keeps
/// its RGBA8 pixels.
pub fn storable_texture_format(
    format: TextureFormatOverride,
    width: u32,
    height: u32,
) -> TextureFormatOverride {
    let whole_blocks = target_format(format)
        .and_then(|(format_id, _)| compression_block_size(format_id))
        .is_none_or(|(block_width, block_height, _)| {
            width.is_multiple_of(block_width) && height.is_multiple_of(block_height)
        });
    if whole_blocks {
        format
    } else {
        TextureFormatOverride::Original
    }
}

/// The extent [`bake_atex_texture`] keeps for a `width` x `height` source: the
/// source extent, scaled down so its longest edge fits `max_size`.
pub fn baked_extent(width: u32, height: u32, max_size: u32) -> (u32, u32) {
    if width <= max_size && height <= max_size {
        return (width, height);
    }
    let scale = max_size as f64 / width.max(height) as f64;
    (
        ((width as f64 * scale).round() as u32).max(1),
        ((height as f64 * scale).round() as u32).max(1),
    )
}

/// Resolve the complete importer compression setting against the exact target.
pub fn resolve_texture_format(
    target_default: TextureFormatOverride,
    compression: TextureCompression,
) -> TextureFormatOverride {
    match compression {
        TextureCompression::None => TextureFormatOverride::Original,
        TextureCompression::Auto => target_default,
        TextureCompression::Bc7 => TextureFormatOverride::Bc,
        TextureCompression::Astc4x4 => TextureFormatOverride::Astc,
        TextureCompression::Etc2 => TextureFormatOverride::Etc2,
    }
}

/// The GPU texture format an importer resolves from the exact target.
pub fn target_texture_format(target: &ImportTarget) -> TextureFormatOverride {
    target.texture_format()
}

/// One baked texture: the ATEX container byte stream plus the RGBA8 pixels
/// after size clamping. Callers that also slice sprites operate on `rgba`.
pub struct BakedTexture {
    pub atex: Vec<u8>,
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Everything `bake_atex_texture` needs beyond the pixels themselves.
pub struct AtexBakeOptions {
    /// Longest edge the baked texture may keep; larger inputs are downscaled.
    pub max_size: u32,
    pub generate_mips: bool,
    pub format: TextureFormatOverride,
    pub premultiply: bool,
    pub input_space: InputColorSpace,
}

/// Bake decoded RGBA8 pixels into an ATEX container: clamp to `max_size`,
/// generate a linear-space mip chain, optionally premultiply alpha, compress
/// each mip per `format`, and serialize the container. Straight-alpha pixels
/// resample weighted by their alpha, as premultiplied ones do by construction.
///
/// This is the single source of truth for turning pixels into an ATEX texture,
/// shared by standalone image importers and embedded-model-texture encoders,
/// so both produce byte-identical output for the same pixels, size cap,
/// format, and color space.
pub fn bake_atex_texture(
    mut rgba: Vec<u8>,
    mut width: u32,
    mut height: u32,
    options: AtexBakeOptions,
) -> Result<BakedTexture, String> {
    let AtexBakeOptions {
        max_size,
        generate_mips,
        format,
        premultiply,
        input_space,
    } = options;
    let is_srgb = matches!(input_space, InputColorSpace::Srgb);
    // sRGB inputs are linearised before resampling and re-encoded as sRGB;
    // linear inputs resample on the raw byte values scaled to `[0, 1]`.
    let to_linear = |bytes: &[u8]| -> Vec<f32> {
        if is_srgb {
            linearize_rgba(bytes)
        } else {
            bytes.iter().map(|b| *b as f32 / 255.0).collect()
        }
    };
    let encode_byte = |buf: &[f32]| -> Vec<u8> {
        if is_srgb {
            encode_srgb(buf)
        } else {
            buf.iter()
                .map(|f| (f.clamp(0.0, 1.0) * 255.0).round() as u8)
                .collect()
        }
    };

    let resample = if premultiply {
        resize_linear_rgba
    } else {
        resize_straight_linear_rgba
    };

    if width > max_size || height > max_size {
        let (new_w, new_h) = baked_extent(width, height, max_size);
        let mut linear_full = to_linear(&rgba);
        if premultiply {
            premultiply_linear(&mut linear_full);
        }
        let resized = resample(&linear_full, width, height, new_w, new_h);
        rgba = encode_byte(&resized);
        width = new_w;
        height = new_h;
    }

    // The GPU contract requires a compressed texture's base extent to be
    // block aligned. Padding only the encoded bytes cannot make that extent
    // valid, and resizing would change authored image/sprite coordinates.
    // Choose one legal format for the entire chain after size limiting;
    // sub-block tail mips of an aligned base remain valid compressed mips.
    let format = match target_format(format) {
        Some((id, _)) => {
            let (block_w, block_h, _) =
                compression_block_size(id).expect("every compression target has a block layout");
            if width.is_multiple_of(block_w) && height.is_multiple_of(block_h) {
                format
            } else {
                TextureFormatOverride::Original
            }
        }
        None => format,
    };

    let mut linear = to_linear(&rgba);
    if premultiply {
        premultiply_linear(&mut linear);
    }

    let mut raw_mips: Vec<(Vec<u8>, u32, u32)> = Vec::new();
    raw_mips.push((encode_byte(&linear), width, height));

    let mut mip_w = width;
    let mut mip_h = height;
    let mut current_linear = linear;
    let mut current_w = width;
    let mut current_h = height;
    if generate_mips {
        while mip_w > 1 || mip_h > 1 {
            mip_w = (mip_w / 2).max(1);
            mip_h = (mip_h / 2).max(1);
            let next = resample(&current_linear, current_w, current_h, mip_w, mip_h);
            raw_mips.push((encode_byte(&next), mip_w, mip_h));
            current_linear = next;
            current_w = mip_w;
            current_h = mip_h;
        }
    }

    let compressed_mips: Vec<_> = raw_mips
        .iter()
        .map(|(data, mw, mh)| compress_mip(data, *mw, *mh, format, input_space))
        .collect::<Result<_, _>>()?;

    let pixel_format = compressed_mips
        .first()
        .map(|m| m.format)
        .unwrap_or(FORMAT_RGBA8);

    let mip_count = compressed_mips.len() as u32;
    let mut atex: Vec<u8> = Vec::new();
    atex.extend_from_slice(ATEX_MAGIC);
    atex.extend_from_slice(&ATEX_V1.to_le_bytes());
    atex.extend_from_slice(&width.to_le_bytes());
    atex.extend_from_slice(&height.to_le_bytes());
    atex.extend_from_slice(&pixel_format.to_le_bytes());
    atex.extend_from_slice(&mip_count.to_le_bytes());
    for mip in &compressed_mips {
        let len = mip.data.len() as u32;
        atex.extend_from_slice(&len.to_le_bytes());
        atex.extend_from_slice(&mip.data);
    }

    Ok(BakedTexture {
        atex,
        rgba,
        width,
        height,
    })
}

#[cfg(test)]
#[path = "tests/compression/mod.rs"]
mod tests;
