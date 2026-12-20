use crate::FontSystem;
use cosmic_text::{AttrsList, Buffer, BufferLine, Ellipsize, LayoutLine, LineEnding, ShapeBuffer, ShapeLine, Shaping};

/// Total stem and advance growth, matching FreeType's ppem / 24 strength.
/// Outline expansion takes half this value on each edge and translates by
/// that half-strength, preserving the horizontal bearing.
pub(crate) fn bold_strength(face: swash::FontRef<'_>, face_weight: u16, requested_weight: u16, size: f32) -> f32 {
    let weight_axis = swash::Tag::from_be_bytes(*b"wght");
    if requested_weight >= 600 && face_weight < 600 && face.variations().find_by_tag(weight_axis).is_none() {
        size / 24.0
    } else {
        0.0
    }
}

pub(crate) struct ParagraphLayout {
    pub(crate) rtl: bool,
    pub(crate) lines: Vec<LayoutLine>,
}

fn apply_bold_strength(shape: &mut ShapeLine, fonts: &mut FontSystem) {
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
        glyph.x_advance += bold_strength(font.as_swash(), face_weight, glyph.font_weight.0, 1.0);
    }
}

/// Adjust the selected glyphs before line breaking, laying out line 0 at
/// `width - text_indent` when `text_indent != 0.0` and `width` is bounded.
pub(crate) fn layout_buffer(
    buffer: &mut Buffer,
    fonts: &mut FontSystem,
    text_indent: f32,
    ellipsize: Ellipsize,
) -> Vec<ParagraphLayout> {
    let metrics = buffer.metrics();
    let width = buffer.size().0;
    let wrap = buffer.wrap();
    let hinting = buffer.hinting();
    let tab_width = buffer.tab_width();
    let mut scratch = ShapeBuffer::default();
    buffer
        .lines
        .iter_mut()
        .enumerate()
        .map(|(paragraph_idx, line)| {
            let mut shape = line.shape(fonts.inner_mut(), tab_width).clone();
            apply_bold_strength(&mut shape, fonts);
            let indent_width = (paragraph_idx == 0 && text_indent != 0.0)
                .then_some(width)
                .flatten()
                .map(|w| (w - text_indent).max(0.0));
            let layout_width = indent_width.or(width);
            let mut lines = Vec::new();
            shape.layout_to_buffer(
                &mut scratch,
                metrics.font_size,
                layout_width,
                wrap,
                ellipsize,
                line.align(),
                &mut lines,
                None,
                hinting,
            );
            if indent_width.is_some()
                && lines.len() > 1
                && let Some(cut_byte) = lines[1].glyphs.iter().map(|glyph| glyph.start).min()
                && cut_byte > 0
                && cut_byte < line.text().len()
            {
                let mut rest_lines = layout_tail(
                    line,
                    &shape,
                    cut_byte,
                    fonts,
                    tab_width,
                    width,
                    &metrics,
                    wrap,
                    hinting,
                    &mut scratch,
                );
                lines.truncate(1);
                lines.append(&mut rest_lines);
            }
            ParagraphLayout { rtl: shape.rtl, lines }
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn layout_tail(
    line: &BufferLine,
    shape: &ShapeLine,
    cut_byte: usize,
    fonts: &mut FontSystem,
    tab_width: u16,
    width: Option<f32>,
    metrics: &cosmic_text::Metrics,
    wrap: cosmic_text::Wrap,
    hinting: cosmic_text::Hinting,
    scratch: &mut ShapeBuffer,
) -> Vec<LayoutLine> {
    let prefix = if shape.rtl && line.text().starts_with('\u{200f}') && cut_byte >= 3 {
        "\u{200f}"
    } else if !shape.rtl && line.text().starts_with('\u{200e}') && cut_byte >= 3 {
        "\u{200e}"
    } else {
        ""
    };
    let prefix_len = prefix.len();
    let tail_text = format!("{prefix}{}", &line.text()[cut_byte..]);
    let src_attrs = line.attrs_list();
    let mut tail_attrs = AttrsList::new(&src_attrs.defaults());
    for (range, attrs) in src_attrs.spans_iter() {
        if range.end > cut_byte {
            let start = range.start.saturating_sub(cut_byte) + prefix_len;
            let end = (range.end - cut_byte) + prefix_len;
            if start < end {
                tail_attrs.add_span(start..end, &attrs.as_attrs());
            }
        }
    }
    let mut tail_line = BufferLine::new(tail_text, LineEnding::None, tail_attrs, Shaping::Advanced);
    tail_line.set_align(line.align());
    let mut tail_shape = tail_line.shape(fonts.inner_mut(), tab_width).clone();
    apply_bold_strength(&mut tail_shape, fonts);
    let mut tail_lines = Vec::new();
    tail_shape.layout_to_buffer(
        scratch,
        metrics.font_size,
        width,
        wrap,
        Ellipsize::None,
        tail_line.align(),
        &mut tail_lines,
        None,
        hinting,
    );
    for l in &mut tail_lines {
        l.glyphs.retain(|g| g.start >= prefix_len);
        for g in &mut l.glyphs {
            g.start += cut_byte - prefix_len;
            g.end += cut_byte - prefix_len;
        }
    }
    tail_lines
}
