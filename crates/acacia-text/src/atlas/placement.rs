use crate::atlas::{AtlasRegion, GlyphAtlas, GlyphRasterMode, SDF_CANONICAL_RASTER_SIZE};
use crate::font_system::FontSystem;
use crate::shaped_text::{GlyphQuad, ShapedText};

/// Smallest target scale the raster path divides by. Window scale factors are
/// clamped positive where they are read, so this only keeps a degenerate value
/// out of the logical-coordinate conversion.
const MIN_TARGET_SCALE: f32 = 0.0001;

fn stroke_key_width(shaped: &ShapedText, font_size: f32, target_scale: f32) -> f32 {
    if shaped.raster_mode == GlyphRasterMode::Sdf {
        (shaped.stroke_width / font_size.max(0.001)) * SDF_CANONICAL_RASTER_SIZE
    } else {
        shaped.stroke_width * target_scale
    }
}

/// Rasterize and pack every glyph of `shaped` (plus its stroked outline when
/// `shaped.stroke_width > 0`) into `atlas` at `target_scale`.
pub fn populate_glyph_atlas(
    shaped: &ShapedText,
    font_system: &mut FontSystem,
    atlas: &mut GlyphAtlas,
    target_scale: f32,
) {
    for line in &shaped.lines {
        for glyph in &line.glyphs {
            let (key, cache_key) = glyph.raster_keys_with_mode(target_scale, shaped.raster_mode);
            if atlas.get_or_insert(font_system, key, cache_key).is_err() {
                continue;
            }
            if shaped.stroke_width > 0.0 {
                // A refused stroke paints nothing, like a refused fill.
                let stroke = stroke_key_width(shaped, glyph.font_size, target_scale);
                let _ = atlas.get_or_insert(font_system, key.stroked(stroke), cache_key);
            }
        }
    }
}

/// Resolve each glyph's bearing, quad size, and normalized atlas UVs from the
/// current placement in `atlas`.
pub fn refresh_glyph_uvs(shaped: &mut ShapedText, atlas: &GlyphAtlas, target_scale: f32) {
    let atlas_width = atlas.width().max(1) as f32;
    let atlas_height = atlas.height().max(1) as f32;
    let logical_per_physical = 1.0 / target_scale.max(MIN_TARGET_SCALE);
    let quad = |region: Option<&AtlasRegion>, font_size: f32| {
        // A glyph with no bitmap -- a space, or one the atlas refused -- paints
        // nothing rather than an empty quad.
        let Some(region) = region.filter(|region| region.width > 0 && region.height > 0) else {
            return GlyphQuad::default();
        };
        let unit = if region.sdf_px_range > 0.0 && region.raster_size > 0.0 {
            font_size / region.raster_size
        } else {
            logical_per_physical
        };
        GlyphQuad {
            offset: [region.left as f32 * unit, -(region.top as f32) * unit],
            size: [region.width as f32 * unit, region.height as f32 * unit],
            uv_min: [region.x as f32 / atlas_width, region.y as f32 / atlas_height],
            uv_max: [
                (region.x as f32 + region.width as f32) / atlas_width,
                (region.y as f32 + region.height as f32) / atlas_height,
            ],
            sdf_px_range: region.sdf_px_range,
        }
    };
    let raster_mode = shaped.raster_mode;
    let stroke_width = shaped.stroke_width;
    let canonical = SDF_CANONICAL_RASTER_SIZE;
    for line in &mut shaped.lines {
        for glyph in &mut line.glyphs {
            let (key, _) = glyph.raster_keys_with_mode(target_scale, raster_mode);
            let fill = quad(atlas.lookup(&key), glyph.font_size);
            glyph.raster_offset = fill.offset;
            [glyph.width, glyph.height] = fill.size;
            glyph.sdf_px_range = fill.sdf_px_range;
            if !fill.is_empty() {
                glyph.uv_min = fill.uv_min;
                glyph.uv_max = fill.uv_max;
            }
            glyph.stroke = if stroke_width > 0.0 {
                let stroke = if raster_mode == GlyphRasterMode::Sdf {
                    (stroke_width / glyph.font_size.max(0.001)) * canonical
                } else {
                    stroke_width * target_scale
                };
                quad(atlas.lookup(&key.stroked(stroke)), glyph.font_size)
            } else {
                GlyphQuad::default()
            };
        }
    }
}
