#[derive(Debug, Clone)]
pub struct ShapedText {
    pub lines: Vec<ShapedLine>,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone)]
pub struct ShapedLine {
    pub glyphs: Vec<ShapedGlyph>,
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
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub uv_min: [f32; 2],
    pub uv_max: [f32; 2],
}
