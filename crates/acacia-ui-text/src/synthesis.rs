use cosmic_text::{Buffer, Ellipsize, LayoutLine, ShapeBuffer};

use crate::FontSystem;

/// Total stem and advance growth, matching FreeType's ppem / 24 strength.
/// Outline expansion takes half this value on each edge and translates by
/// that half-strength, preserving the horizontal bearing.
pub(crate) fn bold_strength(
    face: swash::FontRef<'_>,
    face_weight: u16,
    requested_weight: u16,
    size: f32,
) -> f32 {
    let weight_axis = swash::Tag::from_be_bytes(*b"wght");
    if requested_weight >= 600
        && face_weight < 600
        && face.variations().find_by_tag(weight_axis).is_none()
    {
        size / 24.0
    } else {
        0.0
    }
}

pub(crate) struct ParagraphLayout {
    pub(crate) rtl: bool,
    pub(crate) lines: Vec<LayoutLine>,
}

/// Adjust the selected glyphs before line breaking. The unmodified shape
/// remains cached in the buffer, so repeated layout adds the strength once.
/// Only the advance changes; glyph offsets and bitmap bearings keep the
/// face's placement, independent of the width of each glyph's ink.
pub(crate) fn layout_buffer(buffer: &mut Buffer, fonts: &mut FontSystem) -> Vec<ParagraphLayout> {
    let metrics = buffer.metrics();
    let width = buffer.size().0;
    let wrap = buffer.wrap();
    let hinting = buffer.hinting();
    let tab_width = buffer.tab_width();
    let mut scratch = ShapeBuffer::default();
    buffer
        .lines
        .iter_mut()
        .map(|line| {
            let mut shape = line.shape(fonts.inner_mut(), tab_width).clone();
            for glyph in shape
                .spans
                .iter_mut()
                .flat_map(|span| &mut span.words)
                .flat_map(|word| &mut word.glyphs)
            {
                // FreeType leaves zero advances (combining marks) alone.
                if glyph.x_advance == 0.0 {
                    continue;
                }
                let inner = fonts.inner_mut();
                let Some(face) = inner.db().face(glyph.font_id) else {
                    continue;
                };
                let face_weight = face.weight.0;
                let Some(font) = inner.get_font(glyph.font_id, glyph.font_weight) else {
                    continue;
                };
                // Shaped advances are in em; layout applies each span's size.
                glyph.x_advance +=
                    bold_strength(font.as_swash(), face_weight, glyph.font_weight.0, 1.0);
            }
            let mut lines = Vec::new();
            shape.layout_to_buffer(
                &mut scratch,
                metrics.font_size,
                width,
                wrap,
                Ellipsize::None,
                line.align(),
                &mut lines,
                None,
                hinting,
            );
            ParagraphLayout {
                rtl: shape.rtl,
                lines,
            }
        })
        .collect()
}
