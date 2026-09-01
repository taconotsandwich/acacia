use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug, Clone)]
pub struct ShapedText {
    pub lines: Vec<ShapedLine>,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone)]
pub struct ShapedLine {
    pub glyphs: Vec<ShapedGlyph>,
    /// Original hard-line index in the shaped source text.
    pub source_line: usize,
    /// Paragraph base direction reported by the shaper.
    pub rtl: bool,
    /// Offset from the shaped block origin to the top of this visual line.
    pub top: f32,
    /// Offset from the shaped block origin to the line baseline.
    pub y: f32,
    pub line_height: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct ShapedGlyph {
    pub glyph_id: u16,
    pub font_id: cosmic_text::fontdb::ID,
    pub cache_key: cosmic_text::CacheKey,
    /// Caller-provided rich-text span identifier.
    pub metadata: usize,
    /// Byte range of this shaping cluster within [`ShapedLine::source_line`].
    pub cluster_start: usize,
    pub cluster_end: usize,
    /// Unicode bidirectional embedding level. Odd levels are right-to-left.
    pub bidi_level: u8,
    /// Logical layout position before raster bearings are applied.
    pub layout_x: f32,
    /// Logical cluster advance before raster bounds replace `width`.
    pub advance_width: f32,
    /// Raster-space glyph bounds used for painting.
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub uv_min: [f32; 2],
    pub uv_max: [f32; 2],
}

impl ShapedGlyph {
    pub const fn is_rtl(&self) -> bool {
        self.bidi_level % 2 == 1
    }
}

impl ShapedLine {
    /// Return the visual x position for a UTF-8 byte caret in this source line.
    /// Carets inside a ligature are distributed over its grapheme clusters, and
    /// odd bidi levels reverse the cluster's logical leading/trailing edges.
    pub fn caret_offset_x(&self, text: &str, caret: usize) -> f32 {
        let caret = caret.min(text.len());

        for glyph in &self.glyphs {
            if caret == glyph.cluster_start {
                return glyph_caret_x(glyph, 0.0);
            }
            if caret > glyph.cluster_start && caret < glyph.cluster_end {
                let Some(cluster) = text.get(glyph.cluster_start..glyph.cluster_end) else {
                    continue;
                };
                let mut before = 0;
                let mut total = 0;
                for (offset, _) in cluster.grapheme_indices(true) {
                    if glyph.cluster_start + offset < caret {
                        before += 1;
                    }
                    total += 1;
                }
                let offset = glyph.advance_width * before as f32 / total.max(1) as f32;
                return glyph_caret_x(glyph, offset);
            }
        }

        // In mixed-direction text, the last logical cluster may not be the
        // last glyph in visual order, so resolve trailing edges separately.
        for glyph in &self.glyphs {
            if caret == glyph.cluster_end {
                return glyph_caret_x(glyph, glyph.advance_width);
            }
        }

        0.0
    }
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
