//! The glyph instances of one shaped line, in the order they are drawn: each
//! glyph's fill (from `-webkit-text-fill-color`, falling back to `color`), then
//! the stroke `-webkit-text-stroke` draws along its outline.
//!
//! Every fill of the line goes in before any stroke, so a glyph's neighbour
//! never covers the part of its stroke that reaches past its own ink. A hard
//! `text-shadow` is the same bitmaps again, moved and drawn in one colour
//! before any of them.

use super::geometry::SelectedRun;
use super::*;

use acacia_text::RangeClass;
use acacia_text::{GlyphQuad, ShapedGlyph, ShapedLine};

/// Where a line's glyphs are drawn from: the pen origin its glyph positions
/// are relative to, the baseline the instances are snapped by, and the text
/// atlas sampler the shape's raster mode requires.
#[derive(Clone, Copy)]
pub(super) struct LineOrigin {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) baseline: f32,
    pub(super) sampler: UIImageSampler,
}

/// The colour a shape's glyphs are drawn in: the text's own, and the colour of
/// each range class that declared one for the glyphs it marks.
#[derive(Clone, Copy)]
pub(super) struct Ink<'a> {
    pub(super) color: Color,
    pub(super) ranges: &'a [RangeClass],
}

impl Ink<'_> {
    pub(super) fn of(&self, glyph: &ShapedGlyph) -> Color {
        range_class(self.ranges, glyph.metadata)
            .and_then(|class| class.color)
            .unwrap_or(self.color)
    }
}

/// The class of the range a glyph or decoration run with `metadata` belongs
/// to, when the shape has ranges and that one is in one.
pub(super) fn range_class(ranges: &[RangeClass], metadata: usize) -> Option<&RangeClass> {
    metadata.checked_sub(1).and_then(|index| ranges.get(index))
}

pub(super) fn push_line_glyphs(
    geo: &mut NodeGeometry,
    style: &ComputedStyle,
    line: &ShapedLine,
    origin: LineOrigin,
    opacity: f32,
    ink: Ink<'_>,
    selected: Option<&SelectedRun>,
) {
    for glyph in &line.glyphs {
        // A glyph is drawn in the selection's colour only while the whole
        // cluster it came from is selected: a cluster the selection ends
        // inside is one glyph and cannot be two colours.
        let color = match selected {
            Some(run) if glyph.source_start >= run.range.start && glyph.source_end <= run.range.end => run.color,
            _ => style.text_fill_color.resolve(ink.of(glyph)),
        };
        let rgba = srgb_rgba(color, opacity);
        if rgba[3] > 0.0 {
            push_quad(geo, origin, glyph, glyph.fill(), rgba);
        }
    }
    if style.text_stroke_width > 0.0 {
        // A stroke in `currentcolor` follows the colour of the glyph it
        // outlines, which is a range's where one declared it.
        for glyph in &line.glyphs {
            let stroke = srgb_rgba(style.text_stroke_color.resolve(ink.of(glyph)), opacity);
            if stroke[3] > 0.0 {
                push_quad(geo, origin, glyph, glyph.stroke, stroke);
            }
        }
    }
}

/// The shadow of one shaped line: every bitmap the line draws, its strokes
/// included, from `origin`, which the caller has already moved by the
/// shadow's offset, in the shadow's one colour.
pub(super) fn push_line_shadow(
    geo: &mut NodeGeometry,
    style: &ComputedStyle,
    line: &ShapedLine,
    origin: LineOrigin,
    color: [f32; 4],
) {
    for glyph in &line.glyphs {
        push_quad(geo, origin, glyph, glyph.fill(), color);
    }
    if style.text_stroke_width > 0.0 {
        for glyph in &line.glyphs {
            push_quad(geo, origin, glyph, glyph.stroke, color);
        }
    }
}

/// One bitmap of `glyph`, drawn from its pen. The pen position is logical and
/// the atlas bearing has already been converted back to logical pixels, so the
/// quad stays the same size whatever scale it was rasterized at.
fn push_quad(geo: &mut NodeGeometry, origin: LineOrigin, glyph: &ShapedGlyph, quad: GlyphQuad, color: [f32; 4]) {
    if quad.is_empty() {
        return;
    }
    let index = geo.text.len();
    geo.text_baselines.insert(index, origin.baseline);
    if quad.sdf_px_range > 0.0 {
        geo.text_sdf_ranges.insert(index, quad.sdf_px_range);
    }
    if origin.sampler != UIImageSampler::Smooth {
        geo.text_samplers.insert(index, origin.sampler);
    }
    geo.text.push(UITextInstance {
        position: [origin.x + glyph.x + quad.offset[0], origin.y + glyph.y + quad.offset[1]],
        size: quad.size,
        uv_min: quad.uv_min,
        uv_max: quad.uv_max,
        color,
    });
}
