use cosmic_text::{Attrs, Buffer, Shaping, Wrap};

use crate::font_system::FontSystem;
use crate::shaped_text::{GlyphQuad, ShapedGlyph, ShapedLine};

/// U+2026 HORIZONTAL ELLIPSIS, the character a cut line ends with.
const ELLIPSIS: &str = "\u{2026}";

/// How far a line may exceed the box and still be said to fit, in logical
/// pixels. A line width is a sum of advances, so a line the shaper broke at
/// exactly the box width can land a hair over it, and cutting that line would
/// elide text that does fit.
const FITS: f32 = 0.01;

/// What happens to the part of a line that does not fit the box it is laid out
/// in.
///
/// This is the shaper's own vocabulary. CSS `text-overflow` resolves into it
/// together with the width of the box, because the width a text shapes at is
/// not the width of the box it ends up in: a non-wrapping `white-space` shapes
/// unbounded, and a wrapped line is cut at the box rather than at the width it
/// wrapped to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum LineOverflow {
    /// Every cluster stays where it shaped. Whatever hangs out of the box is
    /// the box's own business to clip.
    #[default]
    Clip,
    /// The clusters that hang past `width` are replaced by a horizontal
    /// ellipsis placed so the ellipsis itself stays inside the box.
    Ellipsis { width: f32 },
}

impl LineOverflow {
    /// The box width lines are cut at, or `None` when nothing is cut.
    fn width(self) -> Option<f32> {
        match self {
            Self::Clip => None,
            Self::Ellipsis { width } => Some(width.max(0.0)),
        }
    }
}

/// The box width a shape is cut at, and the ellipsis each of its attribute
/// spans would be cut with.
///
/// The ellipsis is shaped before the text it may cut, because both go through
/// the shaper's one buffer: by the time a line is known to overflow, the buffer
/// holds that line.
pub(crate) struct Elision {
    width: f32,
    glyphs: Vec<ShapedGlyph>,
}

/// Shape the ellipsis every attribute span in `attrs` may need, or return
/// `None` when nothing is cut or nothing shapes.
pub(crate) fn prepare(
    buffer: &mut Buffer,
    font_system: &mut FontSystem,
    overflow: LineOverflow,
    attrs: &[Attrs<'_>],
) -> Option<Elision> {
    let width = overflow.width()?;
    let glyphs: Vec<ShapedGlyph> = attrs
        .iter()
        .filter_map(|attrs| shape_ellipsis(buffer, font_system, attrs))
        .collect();
    (!glyphs.is_empty()).then_some(Elision { width, glyphs })
}

impl Elision {
    /// Cut `line` at the box and end it with an ellipsis, returning the width
    /// the line ends up with, or `None` when the line fits and nothing changed.
    ///
    /// `line_width` is the width the shaper measured the line at rather than
    /// the extent of its glyphs: a wrapped line ends with the space it wrapped
    /// at, and that space is not part of the width the line is said to have.
    pub(crate) fn elide_line(&self, line: &mut ShapedLine, line_width: f32) -> Option<f32> {
        if line_width <= self.width + FITS {
            return None;
        }
        let (start, end) = extent(&line.glyphs)?;

        // The box cuts the line at its visual end, which is the right edge of
        // an LTR line and the left edge of an RTL one.
        let rtl = line.rtl;
        let edge = if rtl {
            end - self.width
        } else {
            start + self.width
        };
        // Copied out: the line's glyphs are about to be drained into the two
        // sides of the cut.
        let cut = *self.glyph_at(&line.glyphs, edge, rtl);
        let mut ellipsis = *self.glyph_for(cut.metadata);
        let budget = (self.width - ellipsis.advance_width).max(0.0);

        let (kept, dropped): (Vec<ShapedGlyph>, Vec<ShapedGlyph>) =
            line.glyphs.drain(..).partition(|glyph| {
                if rtl {
                    glyph.layout_x + FITS >= end - budget
                } else {
                    glyph.layout_x + glyph.advance_width <= start + budget + FITS
                }
            });
        if dropped.is_empty() {
            line.glyphs = kept;
            return None;
        }

        let seam = if rtl {
            kept.iter().map(|glyph| glyph.layout_x).fold(end, f32::min) - ellipsis.advance_width
        } else {
            kept.iter()
                .map(|glyph| glyph.layout_x + glyph.advance_width)
                .fold(start, f32::max)
        };
        ellipsis.layout_x = seam;
        // The pen is snapped the way the shaper snaps every other glyph's;
        // the atlas contributes the bearing once the ellipsis is rasterized.
        ellipsis.x = seam.trunc();
        ellipsis.y = cut.y;
        ellipsis.bidi_level = u8::from(rtl);
        // The ellipsis stands for the source it replaced, so a caret or a
        // selection edge anywhere inside the elided text resolves to a position
        // inside the ellipsis instead of to no position at all. Only the text
        // of its own span is addressable in its own source offsets, so that is
        // what it covers; when its span lost nothing it stands for the empty
        // range at the seam.
        let (source_start, source_end) =
            elided_source(&dropped, ellipsis.metadata).unwrap_or((cut.source_end, cut.source_end));
        ellipsis.source_start = source_start;
        ellipsis.source_end = source_end;

        line.glyphs = kept;
        if rtl {
            line.glyphs.insert(0, ellipsis);
        } else {
            line.glyphs.push(ellipsis);
        }
        let (start, end) = extent(&line.glyphs)?;
        Some(end - start)
    }

    /// The glyph the box edge falls in, which is the run the ellipsis
    /// continues: an ellipsis in the font of the text it cuts reads as the end
    /// of that text rather than as a mark of its own.
    fn glyph_at<'g>(&self, glyphs: &'g [ShapedGlyph], edge: f32, rtl: bool) -> &'g ShapedGlyph {
        let at_edge = glyphs
            .iter()
            .filter(|glyph| {
                if rtl {
                    glyph.layout_x + glyph.advance_width >= edge
                } else {
                    glyph.layout_x <= edge
                }
            })
            .min_by(|left, right| {
                let key = |glyph: &ShapedGlyph| {
                    if rtl {
                        glyph.layout_x + glyph.advance_width
                    } else {
                        -glyph.layout_x
                    }
                };
                key(left).total_cmp(&key(right))
            });
        at_edge
            .or_else(|| glyphs.first())
            .expect("a line with an extent owns a glyph")
    }

    /// The ellipsis shaped under the attributes of the span `metadata` names,
    /// or the first one when the span shaped none of its own.
    fn glyph_for(&self, metadata: usize) -> &ShapedGlyph {
        self.glyphs
            .iter()
            .find(|glyph| glyph.metadata == metadata)
            .or_else(|| self.glyphs.first())
            .expect("an elision owns at least one ellipsis")
    }
}

/// The source range the dropped glyphs of one span covered.
fn elided_source(dropped: &[ShapedGlyph], metadata: usize) -> Option<(usize, usize)> {
    dropped
        .iter()
        .filter(|glyph| glyph.metadata == metadata)
        .fold(None, |covered, glyph| {
            Some(match covered {
                Some((start, end)) => (start.min(glyph.source_start), end.max(glyph.source_end)),
                None => (glyph.source_start, glyph.source_end),
            })
        })
}

/// The leftmost and rightmost edge the glyphs of a line reach.
fn extent(glyphs: &[ShapedGlyph]) -> Option<(f32, f32)> {
    let start = glyphs
        .iter()
        .map(|glyph| glyph.layout_x)
        .fold(f32::INFINITY, f32::min);
    let end = glyphs
        .iter()
        .map(|glyph| glyph.layout_x + glyph.advance_width)
        .fold(f32::NEG_INFINITY, f32::max);
    (start <= end).then_some((start, end))
}

/// Shape one ellipsis under `attrs`. It is not authored text, so it carries no
/// source range of its own and a font that cannot draw it is not reported as a
/// missing glyph: the run it cuts already reported whatever it could not draw.
fn shape_ellipsis(
    buffer: &mut Buffer,
    font_system: &mut FontSystem,
    attrs: &Attrs<'_>,
) -> Option<ShapedGlyph> {
    buffer.set_size(None, None);
    buffer.set_wrap(Wrap::None);
    buffer.set_text(ELLIPSIS, attrs, Shaping::Advanced, None);
    let paragraphs = crate::synthesis::layout_buffer(buffer, font_system);
    let glyph = paragraphs.first()?.lines.first()?.glyphs.first()?;
    Some(ShapedGlyph {
        glyph_id: glyph.glyph_id,
        font_id: glyph.font_id,
        font_size: glyph.font_size,
        font_weight: glyph.font_weight,
        cache_key_flags: glyph.cache_key_flags,
        metadata: glyph.metadata,
        source_start: 0,
        source_end: 0,
        bidi_level: 0,
        layout_x: 0.0,
        advance_width: glyph.w,
        x: 0.0,
        y: 0.0,
        raster_offset: [0.0, 0.0],
        width: 0.0,
        height: 0.0,
        uv_min: [0.0, 0.0],
        uv_max: [0.0, 0.0],
        stroke: GlyphQuad::default(),
    })
}
