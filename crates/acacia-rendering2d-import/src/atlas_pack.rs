//! Shared sprite-atlas trimming, cropping, power-of-two packing, ATEX baking,
//! and subasset emission used by `SpriteAtlasImporter` and `AsepriteImporter`.

use std::path::Path;

use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportResult, TextureFormatOverride};
use acacia_core::{FilterMode, Rect, TextureColorSpace, TextureWrapMode};
use acacia_import_support::compression::{AtexBakeOptions, bake_atex_texture};
use acacia_import_support::sprite_emit::{StoredSpriteCommon, emit_sprite_outputs};
use acacia_import_support::sprite_settings::TextureCompression;
use acacia_import_support::sprite_slicing::SpriteEmission;
use glam::Vec2;
use image::RgbaImage;

pub(crate) struct AtlasPackSprite {
    pub id_basis: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub trim_rect: Option<Rect>,
    pub pivot: Vec2,
    pub border: Option<[f32; 4]>,
}

pub(crate) struct AtlasPackOptions {
    pub max_size: u32,
    pub padding: u32,
    pub compression: TextureCompression,
    pub color_space: TextureColorSpace,
    pub premultiply: bool,
    pub filter: FilterMode,
    pub wrap: TextureWrapMode,
    pub pixels_per_unit: f32,
}

/// Find `(min_inclusive, max_inclusive)` coordinates of pixels with `alpha > 0`
/// across an entire `width x height` RGBA8 buffer.
pub(crate) fn alpha_bounds(rgba: &[u8], width: u32, height: u32) -> Option<([u32; 2], [u32; 2])> {
    alpha_bounds_in_rect(rgba, width, [0, 0, width, height])
}

/// Find `(min_inclusive, max_inclusive)` source coordinates of pixels with
/// `alpha > 0` inside `rect = [x, y, width, height]` of an RGBA8 buffer with
/// row stride `src_width`.
pub(crate) fn alpha_bounds_in_rect(rgba: &[u8], src_width: u32, rect: [u32; 4]) -> Option<([u32; 2], [u32; 2])> {
    let [rx, ry, rw, rh] = rect;
    if rw == 0 || rh == 0 {
        return None;
    }
    let mut min = [u32::MAX; 2];
    let mut max = [0u32; 2];
    let mut any = false;
    let stride = src_width as usize;
    for y in ry..ry.saturating_add(rh) {
        let row = (y as usize) * stride;
        for x in rx..rx.saturating_add(rw) {
            let alpha_idx = (row + x as usize) * 4 + 3;
            if rgba.get(alpha_idx).copied().unwrap_or(0) > 0 {
                any = true;
                min[0] = min[0].min(x);
                min[1] = min[1].min(y);
                max[0] = max[0].max(x);
                max[1] = max[1].max(y);
            }
        }
    }
    any.then_some((min, max))
}

/// Copy `rect = [x, y, width, height]` out of a `src_width x src_height` RGBA8
/// buffer with checked bounds and fallible allocation.
pub(crate) fn crop_rgba_rect(rgba: &[u8], src_width: u32, src_height: u32, rect: [u32; 4]) -> Result<Vec<u8>, String> {
    let [x, y, w, h] = rect;
    let end_x = u64::from(x) + u64::from(w);
    let end_y = u64::from(y) + u64::from(h);
    if end_x > u64::from(src_width) || end_y > u64::from(src_height) {
        return Err(format!(
            "crop rect ({x}, {y}, {w}x{h}) exceeds source dimensions {src_width}x{src_height}"
        ));
    }
    let expected_src = (src_width as usize)
        .checked_mul(src_height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| "source RGBA byte size overflows".to_string())?;
    if rgba.len() < expected_src {
        return Err(format!(
            "source RGBA buffer length {} smaller than expected {expected_src}",
            rgba.len()
        ));
    }
    let out_len = (w as usize)
        .checked_mul(h as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| "cropped RGBA byte size overflows".to_string())?;
    let mut out = Vec::new();
    out.try_reserve_exact(out_len)
        .map_err(|err| format!("cropped RGBA allocation failed: {err}"))?;
    let row_bytes = (w as usize) * 4;
    let src_stride = (src_width as usize) * 4;
    for ry in 0..(h as usize) {
        let src_start = ((y as usize) + ry) * src_stride + (x as usize) * 4;
        out.extend_from_slice(&rgba[src_start..src_start + row_bytes]);
    }
    Ok(out)
}

pub(crate) fn resolve_texture_format(
    compression: TextureCompression,
    profile_default: &TextureFormatOverride,
) -> TextureFormatOverride {
    match compression {
        TextureCompression::None => TextureFormatOverride::Original,
        TextureCompression::Auto => *profile_default,
        TextureCompression::Bc7 => TextureFormatOverride::Bc,
        TextureCompression::Astc4x4 => TextureFormatOverride::Astc,
        TextureCompression::Etc2 => TextureFormatOverride::Etc2,
    }
}

pub(crate) fn pack_and_emit_atlas(
    ctx: &ImportExecuteRequest,
    source_path: &Path,
    sprites: &[AtlasPackSprite],
    options: &AtlasPackOptions,
) -> Result<ImportResult, AssetRegistryError> {
    let pack_items: Vec<crunch::Item<usize>> = sprites
        .iter()
        .enumerate()
        .map(|(idx, item)| {
            crunch::Item::new(
                idx,
                (item.width as usize).saturating_add(options.padding as usize),
                (item.height as usize).saturating_add(options.padding as usize),
                crunch::Rotation::None,
            )
        })
        .collect();

    let packed = crunch::pack_into_po2(options.max_size as usize, pack_items).map_err(|err| {
        AssetRegistryError::Import(format!(
            "atlas pack failed for '{}' within max_size {}: {err:?}",
            source_path.display(),
            options.max_size
        ))
    })?;

    let page_w = packed.w as u32;
    let page_h = packed.h as u32;
    let mut page = RgbaImage::new(page_w, page_h);

    let mut placed: Vec<Option<SpriteEmission>> = vec![None; sprites.len()];
    for item in packed.items {
        let idx = item.data;
        let sprite = &sprites[idx];
        let dst_x = item.rect.x as u32;
        let dst_y = item.rect.y as u32;
        for ry in 0..sprite.height {
            let row_start = (ry as usize) * (sprite.width as usize) * 4;
            for rx in 0..sprite.width {
                let px_off = row_start + (rx as usize) * 4;
                let pixel = image::Rgba([
                    sprite.rgba[px_off],
                    sprite.rgba[px_off + 1],
                    sprite.rgba[px_off + 2],
                    sprite.rgba[px_off + 3],
                ]);
                page.put_pixel(dst_x + rx, dst_y + ry, pixel);
            }
        }
        let rect = acacia_core::engine::rect_between(
            Vec2::new(dst_x as f32, dst_y as f32),
            Vec2::new((dst_x + sprite.width) as f32, (dst_y + sprite.height) as f32),
        );
        placed[idx] = Some(SpriteEmission {
            id_basis: sprite.id_basis.clone(),
            name: sprite.name.clone(),
            rect,
            trim_rect: sprite.trim_rect,
            pivot: sprite.pivot,
            border: sprite.border,
            mesh: None,
            physics: None,
        });
    }

    let emissions: Vec<SpriteEmission> = placed.into_iter().flatten().collect();
    let texture_format = resolve_texture_format(options.compression, &ctx.target().texture_format());
    let baked = bake_atex_texture(
        page.into_raw(),
        page_w,
        page_h,
        AtexBakeOptions {
            max_size: u32::MAX,
            generate_mips: false,
            format: texture_format,
            premultiply: options.premultiply,
            input_space: options.color_space,
        },
    )
    .map_err(|error| AssetRegistryError::Import(error.to_string()))?;

    let primary = acacia_import_core::typed::write_output(
        ctx,
        ctx.asset_id(),
        None,
        <acacia_image::Texture as acacia_core::Asset>::TYPE_NAME,
        &baked.atex,
        Vec::new(),
    )?;

    let common = StoredSpriteCommon {
        pixels_per_unit: options.pixels_per_unit,
        color_space: options.color_space,
        premultiplied: options.premultiply,
        filter: options.filter,
        wrap: options.wrap,
        normal_map: None,
    };
    let mut sub = emit_sprite_outputs(
        ctx,
        ctx.asset_id(),
        "atlas.acaciadata",
        page_w,
        page_h,
        &emissions,
        &common,
    )?;

    let mut outputs = Vec::with_capacity(1 + sub.len());
    outputs.push(primary);
    outputs.append(&mut sub);
    Ok(ImportResult { outputs })
}
