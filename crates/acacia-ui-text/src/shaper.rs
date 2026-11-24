use std::sync::atomic::{AtomicBool, Ordering};

use cosmic_text::{Attrs, Buffer, Family, Metrics, Shaping, Weight, Wrap};

use crate::decoration;
use crate::direction::{self, Direction, is_direction_mark};
use crate::ellipsis::{self, Elision, LineOverflow};
use crate::font_system::{FontStyle, FontSystem};
use crate::line_break::{BreakPolicy, LineBreaks, is_word_joiner, suppress_word_opportunities};
use crate::prepared_text::PreparedText;
use crate::shaped_text::{GlyphQuad, ShapedGlyph, ShapedLine, ShapedText};
use crate::source_spans::SourceSpans;
use crate::text_ranges::{self, ClassedRange};

#[derive(Clone, Copy, Debug)]
pub struct ShapingSpan<'a> {
    pub text: &'a PreparedText,
    pub family: Option<&'a str>,
    pub font_size: f32,
    pub line_height: f32,
    pub weight: u16,
    /// Requested slant. See [`TextAttributes::style`].
    pub style: FontStyle,
    /// Tracking added to this span's shaped advances, in logical pixels.
    /// See [`TextAttributes::letter_spacing`].
    pub letter_spacing: f32,
    /// Extra width added to this span's word separators, in logical pixels.
    /// See [`TextAttributes::word_spacing`].
    pub word_spacing: f32,
    pub metadata: usize,
}

/// The font attributes one whole prepared text shapes under.
///
/// The rich path names these per span on [`ShapingSpan`]; this is the same set
/// for a text that shapes alone. `Default` is the shaper's own defaults: the
/// fallback family, the fallback weight, and no spacing.
#[derive(Clone, Copy, Debug, Default)]
pub struct TextAttributes<'a> {
    /// Requested family name, or `None` for whichever family the font database
    /// falls back to.
    pub family: Option<&'a str>,
    /// Requested weight, or `None` for the font's own.
    pub weight: Option<u16>,
    /// Width class of the selected face, independent of its weight and slant.
    pub stretch: cosmic_text::Stretch,
    /// Requested slant. It selects a face rather than transforming one, so the
    /// advances it shapes are the selected face's own; only a family that ships
    /// no slanted face has the slant synthesized from its upright design.
    pub style: FontStyle,
    /// CSS `letter-spacing` in logical pixels, added at each shaped cluster
    /// boundary. Because it lands in the advance rather than in a later
    /// placement pass, the same value that widens the ink also moves the line
    /// breaks and the reported width. Zero shapes exactly as an unspaced text
    /// does.
    pub letter_spacing: f32,
    /// CSS `word-spacing` in logical pixels, added to the advance of every word
    /// separator the text contains. Like tracking it lands in the advance, so it
    /// moves line breaks and the reported width as well as the ink, and zero
    /// shapes exactly as an unspaced text does.
    pub word_spacing: f32,
    /// Where the line breaker may break this text.
    pub breaks: BreakPolicy,
    /// The base direction the paragraphs of this text lay out in. `Auto`, the
    /// default, is the direction each paragraph states for itself.
    pub direction: Direction,
    /// What becomes of the part of a line that does not fit the box the text
    /// is laid out in, which CSS `text-overflow` decides. It carries the box
    /// width, because that is not the width the text shapes at.
    pub overflow: LineOverflow,
    /// Runs of the text a script put a class on, sorted and apart. Each shapes
    /// in its class's weight and marks its glyphs for the paint that reads its
    /// colour and decoration; the ellipsis a cut line ends with keeps the
    /// text's own.
    pub ranges: &'a [ClassedRange],
}

/// The Cosmic Text wrap mode a break policy asks for.
fn wrap_mode(breaks: LineBreaks) -> Wrap {
    match breaks {
        LineBreaks::None => Wrap::None,
        LineBreaks::Opportunities => Wrap::Word,
        LineBreaks::OpportunitiesOrClusters => Wrap::WordOrGlyph,
        LineBreaks::Clusters => Wrap::Glyph,
    }
}

/// The text `keep_all` shapes, or `None` when the policy or the text leaves the
/// prepared text unchanged.
fn keep_all_text(text: &PreparedText, breaks: BreakPolicy) -> Option<PreparedText> {
    breaks
        .keep_all
        .then(|| suppress_word_opportunities(text))
        .flatten()
}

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
    buffer: Option<Buffer>,
    metrics: Metrics,
}

impl TextShaper {
    pub fn new(font_system: &mut FontSystem, font_size: f32, line_height: f32) -> Self {
        let metrics = Metrics::new(font_size, line_height);
        let buffer = faces_available_without_warning(font_system)
            .then(|| Buffer::new(font_system.inner_mut(), metrics));
        Self { buffer, metrics }
    }

    pub fn shape(
        &mut self,
        font_system: &mut FontSystem,
        text: &PreparedText,
        attributes: TextAttributes<'_>,
        max_width: f32,
    ) -> ShapedText {
        if !faces_available(font_system) {
            return empty_shape();
        }

        let mut attrs = Attrs::new().stretch(attributes.stretch);
        let resolved_family = attributes
            .family
            .and_then(|name| font_system.resolve_family_name(name));
        let style = font_system.select_style(resolved_family.as_deref(), attributes.style);
        if let Some(name) = resolved_family.as_deref() {
            attrs = attrs.family(Family::Name(name));
        }
        if let Some(w) = attributes.weight {
            attrs = attrs.weight(Weight(w));
        }
        attrs = attrs.style(style.attribute());
        let joined = keep_all_text(text, attributes.breaks);
        let text = joined.as_ref().unwrap_or(text);
        let directed = direction::directed_text(text, attributes.direction, true);
        let text = directed.as_ref().unwrap_or(text);

        let font_size = self.metrics.font_size;
        let uniform = with_tracking(attrs.clone(), attributes.letter_spacing, font_size);
        let mut spans = Vec::new();
        for (segment, metadata) in text_ranges::segments(text, attributes.ranges) {
            push_spacing_spans(
                &mut spans,
                &text.as_str()[segment],
                &text_ranges::attrs(&attrs, attributes.ranges, metadata),
                attributes.letter_spacing,
                attributes.word_spacing,
                font_size,
            );
        }

        let buffer = self
            .buffer
            .get_or_insert_with(|| Buffer::new(font_system.inner_mut(), self.metrics));
        // The ellipsis goes through the same buffer as the text it may cut, so
        // it is shaped first: once the text is in, the buffer is the only copy
        // of the lines the elision reads.
        let elision = ellipsis::prepare(
            buffer,
            font_system,
            attributes.overflow,
            std::slice::from_ref(&attrs),
        );
        buffer.set_size(shaping_width(max_width), None);
        buffer.set_wrap(wrap_mode(attributes.breaks.breaks));
        // A text that needs one attribute set keeps the plain path it had before
        // spacing existed. That is not only cheaper: Cosmic Text's rich path
        // reads line endings differently, and the plain path is the one whose
        // trailing blank line the block layout depends on.
        if let [(only, attrs)] = spans.as_slice() {
            buffer.set_text(only, attrs, Shaping::Advanced, None);
        } else if attributes.ranges.is_empty() {
            buffer.set_rich_text(spans, &uniform, Shaping::Advanced, None);
        } else {
            buffer.set_text(text.as_str(), &uniform, Shaping::Advanced, None);
            text_ranges::set_line_spans(buffer, &spans, &uniform);
        }
        let mut shaped = collect_shape(
            buffer,
            font_system,
            &SourceSpans::single(text),
            elision.as_ref(),
        );
        shaped.ranges = attributes.ranges.iter().map(|range| range.class).collect();
        shaped
    }

    pub fn shape_rich(
        &mut self,
        font_system: &mut FontSystem,
        spans: &[ShapingSpan<'_>],
        breaks: BreakPolicy,
        direction: Direction,
        overflow: LineOverflow,
        max_width: f32,
    ) -> ShapedText {
        if spans.is_empty() || !faces_available(font_system) {
            return empty_shape();
        }

        let joined: Vec<Option<PreparedText>> = spans
            .iter()
            .map(|span| keep_all_text(span.text, breaks))
            .collect();
        let joined: Vec<&PreparedText> = spans
            .iter()
            .zip(&joined)
            .map(|(span, joined)| joined.as_ref().unwrap_or(span.text))
            .collect();
        // Only the first span that has any text opens the paragraph; the rest
        // continue it, and are marked only where a line ending inside them
        // opens another.
        let mut lead = true;
        let directed: Vec<Option<PreparedText>> = joined
            .iter()
            .map(|text| {
                let directed = direction::directed_text(text, direction, lead);
                lead &= text.is_empty();
                directed
            })
            .collect();
        let texts: Vec<&PreparedText> = joined
            .iter()
            .zip(&directed)
            .map(|(text, directed)| directed.as_ref().unwrap_or(text))
            .collect();

        let faces: Vec<(Option<String>, FontStyle)> = spans
            .iter()
            .map(|span| {
                let family = span
                    .family
                    .and_then(|name| font_system.resolve_family_name(name));
                let style = font_system.select_style(family.as_deref(), span.style);
                (family, style)
            })
            .collect();
        let mut rich_spans = Vec::with_capacity(spans.len());
        let mut span_attrs = Vec::with_capacity(spans.len());
        for ((span, text), (family, style)) in spans.iter().zip(&texts).zip(&faces) {
            let mut attrs = Attrs::new()
                .weight(Weight(span.weight))
                .style(style.attribute())
                .metadata(span.metadata)
                .metrics(Metrics::new(span.font_size, span.line_height));
            if let Some(name) = family.as_deref() {
                attrs = attrs.family(Family::Name(name));
            }
            push_spacing_spans(
                &mut rich_spans,
                text.as_str(),
                &attrs,
                span.letter_spacing,
                span.word_spacing,
                span.font_size,
            );
            span_attrs.push(attrs);
        }
        let default = Attrs::new();
        let buffer = self
            .buffer
            .get_or_insert_with(|| Buffer::new(font_system.inner_mut(), self.metrics));
        // One ellipsis per span, shaped before the text: the line an ellipsis
        // ends is cut in the font of the run it cuts.
        let elision = ellipsis::prepare(buffer, font_system, overflow, &span_attrs);
        buffer.set_size(shaping_width(max_width), None);
        buffer.set_wrap(wrap_mode(breaks.breaks));
        buffer.set_rich_text(rich_spans, &default, Shaping::Advanced, None);
        let sources = SourceSpans::concatenated(texts.iter().copied());
        collect_shape(buffer, font_system, &sources, elision.as_ref())
    }

    pub fn set_metrics(&mut self, _font_system: &mut FontSystem, font_size: f32, line_height: f32) {
        let metrics = Metrics::new(font_size, line_height);
        self.metrics = metrics;
        let Some(buffer) = self.buffer.as_mut() else {
            return;
        };
        buffer.set_metrics(metrics);
    }
}

/// Hand tracking to Cosmic Text as a shaping attribute, so it lands in each
/// shaped advance before lines are broken and the width is measured.
///
/// Cosmic Text states its tracking in em, while every length this crate takes
/// is a logical pixel, so the conversion happens here rather than at each
/// caller: the same authored spacing then adds the same number of pixels
/// whatever the font size is.
///
/// Zero tracking leaves the attribute unset rather than setting an explicit
/// zero, so text that asks for no spacing shapes through exactly the path it
/// did before spacing existed.
///
/// Cosmic Text adds the tracking to each shaped glyph, which is one gap per
/// cluster for every cluster that shapes to a single glyph. A cluster that
/// shapes to a base plus a combining mark receives one gap per glyph; that is
/// upstream behaviour this adapter cannot redistribute without undoing the line
/// breaking the tracking already fed.
fn with_tracking(attrs: Attrs<'_>, tracking: f32, font_size: f32) -> Attrs<'_> {
    if tracking == 0.0 || font_size <= 0.0 {
        return attrs;
    }
    attrs.letter_spacing(tracking / font_size)
}

/// The characters CSS `word-spacing` widens: the word separators of CSS Text
/// §8.2, which are the ordinary space, the no-break space, and the handful of
/// scripts that write their word boundary as a character of its own.
///
/// A tab is deliberately absent. Under a collapsing `white-space` mode a tab has
/// already become a space by the time it reaches the shaper, and under a
/// preserving mode it is an indent rather than a word boundary.
fn is_word_separator(character: char) -> bool {
    matches!(
        character,
        '\u{0020}'      // SPACE
            | '\u{00a0}'  // NO-BREAK SPACE
            | '\u{1361}'  // ETHIOPIC WORDSPACE
            | '\u{10100}' // AEGEAN WORD SEPARATOR LINE
            | '\u{10101}' // AEGEAN WORD SEPARATOR DOT
            | '\u{1039f}' // UGARITIC WORD DIVIDER
            | '\u{1091f}' // PHOENICIAN WORD SEPARATOR
    )
}

/// How much spacing a character takes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Spacing {
    /// Ordinary text: letter spacing only.
    Letter,
    /// A word separator: letter spacing plus word spacing.
    Word,
    /// A character this crate inserted: a joiner that tailors line breaking, or
    /// a mark that states the base direction. It is not something the author
    /// wrote, so it takes no spacing at all; without this it would collect a
    /// tracking gap of its own and widen the text.
    None,
}

fn spacing_of(character: char) -> Spacing {
    if is_word_joiner(character) || is_direction_mark(character) {
        Spacing::None
    } else if is_word_separator(character) {
        Spacing::Word
    } else {
        Spacing::Letter
    }
}

/// Push the attribute spans `text` shapes under, giving every word separator a
/// span of its own so the extra width lands in that separator's advance.
///
/// Cosmic Text has no word spacing of its own, so word spacing rides on the same
/// per-glyph tracking letter spacing uses: a separator shapes under the sum of
/// the two, and because a separator is exactly one character the sum is added
/// exactly once per gap. Widening the advance rather than moving glyphs later
/// keeps word spacing visible to line breaking and to measurement, the same way
/// tracking is.
///
/// The spans concatenate back to `text` byte for byte, so the mapping from
/// prepared offsets to source offsets is untouched. When nothing needs its own
/// spacing this pushes one span for the whole text, and Cosmic Text drops spans
/// that match the default attributes, so unspaced text shapes exactly as it did
/// before.
fn push_spacing_spans<'s, 'a>(
    out: &mut Vec<(&'s str, Attrs<'a>)>,
    text: &'s str,
    attrs: &Attrs<'a>,
    letter_spacing: f32,
    word_spacing: f32,
    font_size: f32,
) {
    let uniform = with_tracking(attrs.clone(), letter_spacing, font_size);
    let splits = text.chars().any(|character| match spacing_of(character) {
        Spacing::Letter => false,
        Spacing::Word => word_spacing != 0.0,
        Spacing::None => letter_spacing != 0.0,
    });
    if !splits {
        out.push((text, uniform));
        return;
    }

    let spaced = |spacing: Spacing| match spacing {
        Spacing::Letter => uniform.clone(),
        Spacing::Word => with_tracking(attrs.clone(), letter_spacing + word_spacing, font_size),
        Spacing::None => attrs.clone(),
    };
    let mut run = 0;
    let mut current = text
        .chars()
        .next()
        .map(spacing_of)
        .unwrap_or(Spacing::Letter);
    for (offset, character) in text.char_indices() {
        let spacing = spacing_of(character);
        if spacing != current {
            out.push((&text[run..offset], spaced(current)));
            run = offset;
            current = spacing;
        }
    }
    out.push((&text[run..], spaced(current)));
}

/// Whether every character of `cluster` is one this crate wrote into the text
/// rather than one the author did.
fn is_inserted(cluster: &str) -> bool {
    !cluster.is_empty()
        && cluster
            .chars()
            .all(|character| is_word_joiner(character) || is_direction_mark(character))
}

/// The width to hand the buffer for a text that shapes at `max_width`.
///
/// Cosmic Text lays a right-to-left line out from the width it was given, so an
/// infinite width would place every glyph on it at infinity. `None` is the same
/// unbounded shaping, and it takes each line's own width as that origin, so a
/// text that shapes unbounded is laid out from where it actually ends.
fn shaping_width(max_width: f32) -> Option<f32> {
    max_width.is_finite().then_some(max_width)
}

fn faces_available(font_system: &FontSystem) -> bool {
    if !faces_available_without_warning(font_system) {
        warn_missing_faces_once();
        return false;
    }
    true
}

fn faces_available_without_warning(font_system: &FontSystem) -> bool {
    font_system.face_count() > 0
}

fn empty_shape() -> ShapedText {
    ShapedText {
        lines: Vec::new(),
        width: 0.0,
        height: 0.0,
        stroke_width: 0.0,
        ranges: Vec::new(),
    }
}

fn collect_shape(
    buffer: &mut Buffer,
    font_system: &mut FontSystem,
    sources: &SourceSpans<'_>,
    elision: Option<&Elision>,
) -> ShapedText {
    let line_starts = sources.buffer_line_starts(buffer);
    let mut lines = Vec::new();
    let mut total_width: f32 = 0.0;
    let mut total_height: f32 = 0.0;

    let paragraphs = crate::synthesis::layout_buffer(buffer, font_system);
    for (source_line, (paragraph, source)) in paragraphs.into_iter().zip(&buffer.lines).enumerate()
    {
        for run in paragraph.lines {
            let line_height = run.line_height_opt.unwrap_or(buffer.metrics().line_height);
            let line_top = total_height;
            let glyph_height = run.max_ascent + run.max_descent;
            let centering_offset = (line_height - glyph_height) / 2.0;
            let line_y = line_top + centering_offset + run.max_ascent;
            let line_start = line_starts.get(source_line).copied().unwrap_or(0);
            let mut glyphs = Vec::new();

            for glyph in run.glyphs.iter() {
                let cluster = source
                    .text()
                    .get(glyph.start..glyph.end)
                    .unwrap_or_default();
                // A joiner is this crate's own line-break tailoring and a direction
                // mark its own reading of `direction`, not authored text. They shape
                // to zero-width glyphs, and letting those glyphs out would give
                // selection, caret movement and the atlas clusters the author never
                // wrote.
                if is_inserted(cluster) {
                    continue;
                }
                let source = sources.resolve(line_start + glyph.start..line_start + glyph.end);
                if glyph.glyph_id == 0 {
                    font_system
                        .report_missing_glyph(glyph.font_id, source.text().unwrap_or(cluster));
                }
                // Placement stays logical: the pen is snapped to the logical pixel
                // grid here, and the atlas contributes physical bearings converted
                // back to logical pixels once the glyph is rasterized.
                let placement = glyph.physical((0.0, 0.0), 1.0);
                let shaped = ShapedGlyph {
                    glyph_id: glyph.glyph_id,
                    font_id: glyph.font_id,
                    font_size: glyph.font_size,
                    font_weight: glyph.font_weight,
                    cache_key_flags: glyph.cache_key_flags,
                    metadata: glyph.metadata,
                    source_start: source.range.start,
                    source_end: source.range.end,
                    bidi_level: glyph.level.number(),
                    layout_x: glyph.x,
                    advance_width: glyph.w,
                    x: placement.x as f32,
                    y: line_y + placement.y as f32,
                    raster_offset: [0.0, 0.0],
                    width: 0.0,
                    height: 0.0,
                    uv_min: [0.0, 0.0],
                    uv_max: [0.0, 0.0],
                    stroke: GlyphQuad::default(),
                };
                glyphs.push(shaped);
            }

            total_height = total_height.max(line_top + line_height);

            let mut line = ShapedLine {
                glyphs,
                decorations: Vec::new(),
                source_line,
                rtl: paragraph.rtl,
                top: line_top,
                y: line_y,
                line_height,
            };
            // A line is cut once it is laid out: the width it overflows is the
            // box's, which the line breaker never saw, and the clusters it keeps
            // are the ones the breaker already put on this line.
            let line_width = elision
                .and_then(|elision| elision.elide_line(&mut line, run.w))
                .unwrap_or(run.w);
            // The rules follow the glyphs that survived the cut, so they are placed
            // after it rather than over text an ellipsis replaced.
            line.decorations = decoration::line_runs(&line.glyphs, line_y, font_system);
            total_width = total_width.max(line_width);
            lines.push(line);
        }
    }

    ShapedText {
        lines,
        width: total_width,
        height: total_height,
        stroke_width: 0.0,
        ranges: Vec::new(),
    }
}

#[cfg(test)]
#[path = "tests/shaper/mod.rs"]
mod tests;
