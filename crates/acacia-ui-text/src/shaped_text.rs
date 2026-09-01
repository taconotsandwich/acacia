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
