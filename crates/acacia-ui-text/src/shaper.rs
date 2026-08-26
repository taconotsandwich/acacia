use std::sync::atomic::{AtomicBool, Ordering};

use cosmic_text::{Attrs, Buffer, Family, Metrics, Shaping, Weight};

use crate::font_system::FontSystem;
use crate::shaped_text::{ShapedGlyph, ShapedLine, ShapedText};

/// Guards the missing-faces warning so it fires once per process rather than
/// every frame when text shaping runs against an empty font database.
static WARNED_MISSING_FACES: AtomicBool = AtomicBool::new(false);

fn warn_missing_faces_once() {
    if !WARNED_MISSING_FACES.swap(true, Ordering::Relaxed) {
        tracing::warn!(
            "text shaping requested but no font faces are registered; text will not \
             render. Enable the `embedded-font` feature of acacia-ui-text or register a \
             font with FontSystem::register_font_data."
        );
    }
}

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
        // With no faces available (e.g. `embedded-font` off and no game font
        // registered yet) cosmic-text has nothing to shape against. Degrade to
        // empty output instead of feeding an empty database into the shaper.
        if font_system.face_count() == 0 {
            warn_missing_faces_once();
            return ShapedText {
                lines: Vec::new(),
                width: 0.0,
                height: 0.0,
            };
        }

        let mut attrs = Attrs::new();
        let resolved_family = family.and_then(|name| font_system.resolve_family_name(name));
        if let Some(name) = resolved_family.as_deref() {
            attrs = attrs.family(Family::Name(name));
        }
        if let Some(w) = weight {
            attrs = attrs.weight(Weight(w));
        }

        self.buffer.set_size(Some(max_width), None);
        self.buffer.set_text(text, &attrs, Shaping::Advanced, None);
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
        self.buffer.set_metrics(metrics);
        // 0.12's `Buffer::set_metrics` relaid out eagerly; 0.19 only marks the
        // buffer dirty, so reshape here to keep `layout_runs` valid without a
        // follow-up `shape` call.
        self.buffer
            .shape_until_scroll(font_system.inner_mut(), false);
    }
}

#[cfg(test)]
#[path = "tests/shaper/mod.rs"]
mod tests;
