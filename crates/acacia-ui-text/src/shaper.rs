use cosmic_text::{Attrs, Buffer, Family, Metrics, Shaping, Weight};

use crate::font_system::FontSystem;
use crate::shaped_text::{ShapedGlyph, ShapedLine, ShapedText};

pub struct TextShaper {
    buffer: Buffer,
}

impl TextShaper {
    pub fn new(font_system: &mut FontSystem, font_size: f32, line_height: f32) -> Self {
        let metrics = Metrics::new(font_size, line_height);
        let buffer = Buffer::new(font_system.inner_mut(), metrics);
        Self { buffer }
    }

    pub fn shape(
        &mut self,
        font_system: &mut FontSystem,
        text: &str,
        family: Option<&str>,
        weight: Option<u16>,
        max_width: f32,
    ) -> ShapedText {
        let mut attrs = Attrs::new();
        let resolved_family = family.and_then(|name| font_system.resolve_family_name(name));
        if let Some(name) = resolved_family.as_deref() {
            attrs = attrs.family(Family::Name(name));
        }
        if let Some(w) = weight {
            attrs = attrs.weight(Weight(w));
        }

        self.buffer
            .set_size(font_system.inner_mut(), Some(max_width), None);
        self.buffer
            .set_text(font_system.inner_mut(), text, attrs, Shaping::Advanced);
        self.buffer
            .shape_until_scroll(font_system.inner_mut(), false);

        let mut lines = Vec::new();
        let mut total_width: f32 = 0.0;
        let mut total_height: f32 = 0.0;

        for run in self.buffer.layout_runs() {
            let line_y = run.line_y;
            let line_height = run.line_height;
            let mut glyphs = Vec::new();

            for glyph in run.glyphs.iter() {
                let physical = glyph.physical((0.0, 0.0), 1.0);
                let shaped = ShapedGlyph {
                    glyph_id: glyph.glyph_id,
                    font_id: glyph.font_id,
                    cache_key: physical.cache_key,
                    x: physical.x as f32,
                    y: line_y + physical.y as f32,
                    width: glyph.w,
                    height: line_height,
                    uv_min: [0.0, 0.0],
                    uv_max: [0.0, 0.0],
                };
                total_width = total_width.max(glyph.x + glyph.w);
                glyphs.push(shaped);
            }

            total_height = total_height.max(line_y + line_height);

            lines.push(ShapedLine {
                glyphs,
                y: line_y,
                line_height,
            });
        }

        ShapedText {
            lines,
            width: total_width,
            height: total_height,
        }
    }

    pub fn set_metrics(&mut self, font_system: &mut FontSystem, font_size: f32, line_height: f32) {
        let metrics = Metrics::new(font_size, line_height);
        self.buffer.set_metrics(font_system.inner_mut(), metrics);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font_system::FontSystem;

    #[test]
    fn shape_hello_world() {
        let mut fs = FontSystem::new();
        let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);

        let shaped = shaper.shape(&mut fs, "Hello World", None, None, 500.0);

        assert!(!shaped.lines.is_empty(), "should produce at least one line");

        let total_glyphs: usize = shaped.lines.iter().map(|l| l.glyphs.len()).sum();
        assert!(total_glyphs > 0, "should produce glyphs");
        assert!(shaped.width > 0.0, "shaped text should have positive width");
        assert!(
            shaped.height > 0.0,
            "shaped text should have positive height"
        );
    }

    #[test]
    fn reshaping_different_text_produces_different_result() {
        let mut fs = FontSystem::new();
        let mut shaper = TextShaper::new(&mut fs, 16.0, 20.0);

        let shaped_a = shaper.shape(&mut fs, "Hello", None, None, 500.0);
        let shaped_b = shaper.shape(&mut fs, "World!", None, None, 500.0);

        let glyphs_a: usize = shaped_a.lines.iter().map(|l| l.glyphs.len()).sum();
        let glyphs_b: usize = shaped_b.lines.iter().map(|l| l.glyphs.len()).sum();

        // "Hello" and "World!" have different character counts, so glyph counts
        // or widths should differ.
        let differs = glyphs_a != glyphs_b || (shaped_a.width - shaped_b.width).abs() > 0.01;
        assert!(
            differs,
            "different text should produce different shaped output"
        );
    }
}
