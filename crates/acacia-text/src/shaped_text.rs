use crate::RangeClass;
use unicode_segmentation::UnicodeSegmentation;

use crate::atlas::{GlyphKey, GlyphRasterMode};
use crate::decoration::DecorationRun;

#[derive(Debug, Clone)]
pub struct ShapedText {
    pub lines: Vec<ShapedLine>,
    pub width: f32,
    pub height: f32,
    /// Logical `-webkit-text-stroke-width` the glyphs' stroke quads were placed for;
    /// zero when no stroke was asked of this text.
    pub stroke_width: f32,
    /// How this text's glyphs were placed into the shared [`crate::GlyphAtlas`].
    pub raster_mode: GlyphRasterMode,
    /// The classes of the ranges the text shaped with. A glyph or decoration
    /// run whose metadata is `i + 1` is drawn in `ranges[i]`; empty when the
    /// text has no ranges, metadata then being the caller's own.
    pub ranges: Vec<RangeClass>,
}

#[derive(Debug, Clone)]
pub struct ShapedLine {
    pub glyphs: Vec<ShapedGlyph>,
    /// Where the rules of `text-decoration` go for the runs on this line, in
    /// this shape's own coordinates. They are placed from the fonts the line
    /// shaped in whether or not anything asked for a rule, so drawing one is a
    /// paint decision that never reshapes the text.
    pub decorations: Vec<DecorationRun>,
    /// Original hard-line index in the shaped source text.
    pub source_line: usize,
    /// Paragraph base direction reported by the shaper.
    pub rtl: bool,
    /// Offset from the shaped block origin to the top of this visual line.
    pub top: f32,
    /// Offset from the shaped block origin to the line baseline.
    pub y: f32,
    pub line_height: f32,
    /// How far the line's text reaches above its baseline: the largest ascent
    /// of the fonts its glyphs are set in, at their sizes. With `descent` it
    /// is the content area the text needs (CSS 2.1 §10.6.1), which a line box
    /// builder may put on whole device pixels before adding the leading.
    pub ascent: f32,
    /// How far the line's text reaches below its baseline, as a positive
    /// distance: the largest descent of the fonts its glyphs are set in.
    pub descent: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct ShapedGlyph {
    pub glyph_id: u16,
    pub font_id: cosmic_text::fontdb::ID,
    /// Logical CSS font size this glyph was shaped at. Rasterization multiplies
    /// it by the target scale; shaping and layout never do.
    pub font_size: f32,
    /// Requested weight. Part of the rasterizer key because a face can be
    /// synthetically emboldened towards it.
    pub font_weight: cosmic_text::fontdb::Weight,
    /// Rasterizer flags carried through from shaping.
    pub cache_key_flags: cosmic_text::CacheKeyFlags,
    /// Caller-provided rich-text span identifier.
    pub metadata: usize,
    /// Byte range of the source text this shaping cluster came from, resolved
    /// through the preparation mapping. Preparation rewrites text before it is
    /// shaped, so this is deliberately not an offset into the shaped string:
    /// selection, caret placement, and diagnostics all address source bytes.
    pub source_start: usize,
    pub source_end: usize,
    /// Unicode bidirectional embedding level. Odd levels are right-to-left.
    pub bidi_level: u8,
    /// Logical layout position before raster bearings are applied.
    pub layout_x: f32,
    /// Logical cluster advance, independent of the rasterized bounds.
    pub advance_width: f32,
    /// Logical raster origin: the pen this glyph's bitmap is drawn from, before
    /// the atlas bearing. Inline layout translates it alongside `layout_x`.
    pub x: f32,
    pub y: f32,
    /// Atlas bearing in logical pixels, from the raster origin to the top-left
    /// of the painted quad. Zero until the glyph has an atlas region.
    pub raster_offset: [f32; 2],
    /// Logical size of the painted quad: the physical atlas region divided by
    /// the target scale. Zero until the glyph has an atlas region, and zero for
    /// a glyph that rasterizes empty.
    pub width: f32,
    pub height: f32,
    pub uv_min: [f32; 2],
    pub uv_max: [f32; 2],
    /// Normalized SDF px range (`0.0` when bitmap coverage).
    pub sdf_px_range: f32,
    /// Where the stroke drawn along this glyph's outline paints, from the same
    /// raster origin as its fill. Empty until a stroke was placed for it.
    pub stroke: GlyphQuad,
}

/// One painted bitmap of a glyph: its bearing from the glyph's raster origin
/// and its size, both logical, and the atlas rectangle it samples.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GlyphQuad {
    pub offset: [f32; 2],
    pub size: [f32; 2],
    pub uv_min: [f32; 2],
    pub uv_max: [f32; 2],
    pub sdf_px_range: f32,
}

impl GlyphQuad {
    /// Whether the quad covers any pixel at all.
    pub fn is_empty(&self) -> bool {
        self.size[0] <= 0.0 || self.size[1] <= 0.0
    }
}

impl ShapedGlyph {
    /// The glyph's filled bitmap, as a quad like its stroke.
    pub fn fill(&self) -> GlyphQuad {
        GlyphQuad {
            offset: self.raster_offset,
            size: [self.width, self.height],
            uv_min: self.uv_min,
            uv_max: self.uv_max,
            sdf_px_range: self.sdf_px_range,
        }
    }

    pub const fn is_rtl(&self) -> bool {
        self.bidi_level % 2 == 1
    }

    /// Atlas key plus the rasterizer key it stands for, at `target_scale`
    /// physical pixels per logical pixel. Both carry the same physical size, so
    /// one atlas key always names one bitmap.
    ///
    /// The bitmap is requested at the pixel-grid origin rather than at this
    /// glyph's subpixel position: the atlas holds one entry per rasterization
    /// of a glyph, so a pen between pixels reuses that entry instead of
    /// depending on whichever subpixel bin was rasterized into it first. Every
    /// other input the rasterizer reads -- the weight it instances a variable
    /// face to, and the flags that synthesize a slant -- is in the atlas key,
    /// so nothing else two glyphs disagree about can collide there.
    pub fn raster_keys(&self, target_scale: f32) -> (GlyphKey, cosmic_text::CacheKey) {
        self.raster_keys_with_mode(target_scale, GlyphRasterMode::Smooth)
    }

    /// Atlas key plus rasterizer key for `mode` (smooth bitmap, canonical SDF,
    /// or 1-bit unhinted pixel mask).
    pub fn raster_keys_with_mode(&self, target_scale: f32, mode: GlyphRasterMode) -> (GlyphKey, cosmic_text::CacheKey) {
        let (raster_size, scale, flags) = match mode {
            GlyphRasterMode::Sdf => (
                crate::atlas::SDF_CANONICAL_RASTER_SIZE,
                1.0,
                self.cache_key_flags | cosmic_text::CacheKeyFlags::DISABLE_HINTING,
            ),
            GlyphRasterMode::Pixel => (
                self.font_size,
                target_scale,
                self.cache_key_flags | cosmic_text::CacheKeyFlags::DISABLE_HINTING,
            ),
            GlyphRasterMode::Smooth => (self.font_size, target_scale, self.cache_key_flags),
        };
        let key = GlyphKey::new(self.font_id, self.glyph_id, raster_size, scale, self.font_weight, flags);
        let key = match mode {
            GlyphRasterMode::Smooth => key,
            GlyphRasterMode::Sdf => key.sdf(),
            GlyphRasterMode::Pixel => key.pixel(),
        };
        let (cache_key, _, _) = cosmic_text::CacheKey::new(
            self.font_id,
            self.glyph_id,
            key.raster_size(),
            (0.0, 0.0),
            self.font_weight,
            flags,
        );
        (key, cache_key)
    }
}

impl ShapedLine {
    /// Return the visual x position for a caret at a UTF-8 byte offset in the
    /// source text this line was prepared from. Carets inside one cluster --
    /// a ligature, or a white-space run that preparation collapsed into a
    /// single space -- are distributed over the source grapheme clusters it
    /// covers, and odd bidi levels reverse the cluster's logical
    /// leading/trailing edges.
    pub fn caret_offset_x(&self, source: &str, caret: usize) -> f32 {
        let caret = caret.min(source.len());

        for glyph in &self.glyphs {
            if caret == glyph.source_start || (caret > glyph.source_start && caret < glyph.source_end) {
                return cluster_edge_x(glyph, source, caret);
            }
        }

        // In mixed-direction text, the last logical cluster may not be the
        // last glyph in visual order, so resolve trailing edges separately.
        for glyph in &self.glyphs {
            if caret == glyph.source_end {
                return cluster_edge_x(glyph, source, caret);
            }
        }

        0.0
    }

    /// Top-left logical quad origin of `glyph` on this line under `raster_mode`.
    ///
    /// [`GlyphRasterMode::Pixel`] snaps the line's baseline and each glyph's
    /// bearing to whole logical pixels so every glyph on the line shares one
    /// integer row; [`GlyphRasterMode::Smooth`] and [`GlyphRasterMode::Sdf`]
    /// preserve subpixel layout coordinates.
    pub fn glyph_quad_position(&self, glyph: &ShapedGlyph, raster_mode: GlyphRasterMode) -> [f32; 2] {
        match raster_mode {
            GlyphRasterMode::Pixel => [
                (glyph.x + glyph.raster_offset[0]).round(),
                self.y.round() + (glyph.y - self.y).round() + glyph.raster_offset[1].round(),
            ],
            GlyphRasterMode::Smooth | GlyphRasterMode::Sdf => {
                [glyph.x + glyph.raster_offset[0], glyph.y + glyph.raster_offset[1]]
            }
        }
    }
}

/// Logical top-left offset that centres a shaped text box of `layout_size`
/// around `(0, 0)` under `raster_mode`.
///
/// [`GlyphRasterMode::Pixel`] rounds the half-extents down to whole logical
/// pixels so odd-width or fractional-line-height boxes do not shift every
/// glyph onto a half-pixel boundary; other modes keep exact half-extents.
pub fn centered_origin_pixels(layout_size: [f32; 2], raster_mode: GlyphRasterMode) -> [f32; 2] {
    let width = layout_size[0].max(1.0);
    let height = layout_size[1].max(1.0);
    match raster_mode {
        GlyphRasterMode::Pixel => [-(width * 0.5).floor(), (height * 0.5).floor()],
        GlyphRasterMode::Smooth | GlyphRasterMode::Sdf => [-width * 0.5, height * 0.5],
    }
}

/// The visual x of one cluster edge: where a caret at source offset `caret`
/// sits inside `glyph`. Offsets before the cluster answer its leading edge and
/// offsets past it its trailing edge, so a caller that already knows which
/// cluster owns an offset never has to clamp first.
pub(crate) fn cluster_edge_x(glyph: &ShapedGlyph, source: &str, caret: usize) -> f32 {
    if caret <= glyph.source_start {
        return glyph_caret_x(glyph, 0.0);
    }
    if caret >= glyph.source_end {
        return glyph_caret_x(glyph, glyph.advance_width);
    }
    let Some(cluster) = source.get(glyph.source_start..glyph.source_end) else {
        return glyph_caret_x(glyph, 0.0);
    };
    let mut before = 0;
    let mut total = 0;
    for (offset, _) in cluster.grapheme_indices(true) {
        if glyph.source_start + offset < caret {
            before += 1;
        }
        total += 1;
    }
    glyph_caret_x(glyph, glyph.advance_width * before as f32 / total.max(1) as f32)
}

/// Every source offset a caret can occupy inside one cluster: its leading edge,
/// each grapheme boundary preparation left inside it, and its trailing edge.
pub(crate) fn cluster_edges<'a>(glyph: &'a ShapedGlyph, source: &'a str) -> impl Iterator<Item = usize> + 'a {
    let interior = source.get(glyph.source_start..glyph.source_end).unwrap_or_default();
    std::iter::once(glyph.source_start)
        .chain(
            interior
                .grapheme_indices(true)
                .skip(1)
                .map(move |(offset, _)| glyph.source_start + offset),
        )
        .chain(std::iter::once(glyph.source_end))
}

fn glyph_caret_x(glyph: &ShapedGlyph, offset: f32) -> f32 {
    if glyph.is_rtl() {
        glyph.layout_x + glyph.advance_width - offset
    } else {
        glyph.layout_x + offset
    }
}

#[cfg(test)]
#[path = "tests/shaped_text/mod.rs"]
mod tests;
