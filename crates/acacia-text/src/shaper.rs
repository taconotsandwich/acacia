use std::sync::atomic::{AtomicBool, Ordering};

use crate::{Direction, FontStyle, OverflowWrap, TextAlign, UnicodeBidi, WhiteSpace, WordBreak};
use cosmic_text::{
    Attrs, Buffer, Ellipsize, EllipsizeHeightLimit, Family, Metrics, Shaping, TextDecoration, UnderlineStyle, Weight,
    Wrap,
};

use crate::decoration;
use crate::direction::{self, is_direction_mark};
use crate::ellipsis::{self, Elision, LineOverflow};
use crate::font_system::{FontSystem, font_style_attribute};
use crate::line_break::{
    BreakPolicy, LineBreaks, allow_cluster_breaks, forbid_breaks, is_word_joiner, suppress_word_opportunities,
};
use crate::prepared_text::PreparedText;
use crate::shaped_text::{GlyphQuad, ShapedGlyph, ShapedLine, ShapedText};
use crate::shaper_flow::{apply_first_line_indent, justify_shaped_line, split_family_runs};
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
    /// Bidirectional algorithm override (`normal`, `isolate`, `bidi-override`, ...).
    pub unicode_bidi: UnicodeBidi,
    /// Paragraph alignment (`justify` enables inter-word justification on wrapped lines).
    pub text_align: TextAlign,
    /// First-line indentation in logical pixels.
    pub text_indent: f32,
    /// Optional resolved `text-underline-offset` in logical pixels downward from baseline.
    pub text_underline_offset: Option<f32>,
}

/// One span inside a styled rich shaping call, carrying per-span breaking and bidi rules.
#[derive(Clone, Copy, Debug)]
pub struct RichSpan<'a> {
    pub span: ShapingSpan<'a>,
    pub white_space: WhiteSpace,
    pub word_break: WordBreak,
    pub overflow_wrap: OverflowWrap,
    pub direction: Direction,
    pub unicode_bidi: UnicodeBidi,
    pub underline_offset: Option<f32>,
    /// The embedding level (UAX #9) the span's text resolved to over the
    /// paragraph it is part of, or `None` to resolve it from the span's own
    /// `direction` and `unicode_bidi`. Once any span of a call states one,
    /// every span is laid out at exactly its level (a span stating none at
    /// the base level of [`RichShapingOptions::direction`]), shaped in that
    /// level's direction, and spans at one level shape as one run.
    pub bidi_level: Option<u8>,
}

impl<'a> From<ShapingSpan<'a>> for RichSpan<'a> {
    fn from(span: ShapingSpan<'a>) -> Self {
        Self {
            span,
            white_space: WhiteSpace::Normal,
            word_break: WordBreak::Normal,
            overflow_wrap: OverflowWrap::Normal,
            direction: Direction::Ltr,
            unicode_bidi: UnicodeBidi::Normal,
            underline_offset: None,
            bidi_level: None,
        }
    }
}

/// Container-level options for [`TextShaper::shape_rich_styled`].
#[derive(Clone, Copy, Debug, Default)]
pub struct RichShapingOptions {
    pub breaks: BreakPolicy,
    pub direction: Direction,
    pub overflow: LineOverflow,
    pub text_align: TextAlign,
    pub text_indent: f32,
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
    breaks.keep_all.then(|| suppress_word_opportunities(text)).flatten()
}

/// Guards the missing-faces warning so it fires once per process rather than
/// every frame when text shaping runs against an empty font database.
static WARNED_MISSING_FACES: AtomicBool = AtomicBool::new(false);

fn warn_missing_faces_once() {
    if !WARNED_MISSING_FACES.swap(true, Ordering::Relaxed) {
        tracing::warn!(
            "text shaping requested but no font faces are registered; text will not \
             render. Enable the `embedded-font` feature of acacia-text or register a \
             font with FontSystem::register_font_data."
        );
    }
}

/// Decoration set on shaped attributes so `cosmic-text` populates
/// `LayoutLine::decorations` with font-metric underline, strikeout and ascent
/// values without enabling any painting inside `cosmic-text`.
const METRIC_DECORATION: TextDecoration = TextDecoration {
    underline: UnderlineStyle::Single,
    underline_color_opt: None,
    strikethrough: true,
    strikethrough_color_opt: None,
    overline: true,
    overline_color_opt: None,
};

/// The metrics a `cosmic-text` buffer is built with: the shaper's own, but
/// for a line height of zero, which the buffer refuses. The buffer's line
/// height is never read, since each line's height comes from the shaper's
/// metrics or its own span, so a zero line height lays out as a line box of
/// zero height.
fn buffer_metrics(metrics: Metrics) -> Metrics {
    Metrics::new(
        metrics.font_size,
        if metrics.line_height == 0.0 {
            1.0
        } else {
            metrics.line_height
        },
    )
}

pub struct TextShaper {
    buffer: Option<Buffer>,
    metrics: Metrics,
}

impl TextShaper {
    pub fn new(font_system: &mut FontSystem, font_size: f32, line_height: f32) -> Self {
        let metrics = Metrics::new(font_size, line_height);
        let buffer = faces_available_without_warning(font_system)
            .then(|| Buffer::new(font_system.inner_mut(), buffer_metrics(metrics)));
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

        let weight = attributes.weight.unwrap_or(400);
        let chain = attributes
            .family
            .map(|name| font_system.resolve_family_chain(name, weight, attributes.style))
            .unwrap_or_default();
        let primary_family = chain.first().map(|c| c.family.as_str());
        let style = font_system.select_style(primary_family, attributes.style);
        let mut attrs = Attrs::new().stretch(attributes.stretch);
        if let Some(name) = primary_family {
            attrs = attrs.family(Family::Name(name));
        }
        if let Some(w) = attributes.weight {
            attrs = attrs.weight(Weight(w));
        }
        attrs = attrs.style(font_style_attribute(style));
        attrs.text_decoration = METRIC_DECORATION;
        let joined = keep_all_text(text, attributes.breaks);
        let text = joined.as_ref().unwrap_or(text);
        let bidi = (attributes.unicode_bidi != UnicodeBidi::Plaintext)
            .then(|| direction::wrap_unicode_bidi(text, attributes.direction, attributes.unicode_bidi))
            .flatten();
        let text = bidi.as_ref().unwrap_or(text);
        let directed = (attributes.unicode_bidi == UnicodeBidi::Normal)
            .then(|| direction::directed_text(text, attributes.direction, true))
            .flatten();
        let text = directed.as_ref().unwrap_or(text);

        let font_size = self.metrics.font_size;
        let uniform = with_tracking(attrs.clone(), attributes.letter_spacing, font_size);
        let mut spans = Vec::new();
        for (segment, metadata) in text_ranges::segments(text, attributes.ranges) {
            let base = text_ranges::attrs(&attrs, attributes.ranges, metadata);
            let seg_weight = attributes
                .ranges
                .get(metadata.saturating_sub(1))
                .and_then(|r| r.class.font_weight)
                .unwrap_or(weight);
            for (piece, fam) in split_family_runs(font_system, &text.as_str()[segment], &chain, seg_weight) {
                let piece_attrs = match fam {
                    Some(name) => base.clone().family(Family::Name(name)),
                    None => base.clone(),
                };
                push_spacing_spans(
                    &mut spans,
                    piece,
                    &piece_attrs,
                    attributes.letter_spacing,
                    attributes.word_spacing,
                    font_size,
                );
            }
        }

        let buffer = self
            .buffer
            .get_or_insert_with(|| Buffer::new(font_system.inner_mut(), buffer_metrics(self.metrics)));
        let wrap = wrap_mode(attributes.breaks.breaks);
        let native_ellipsis = match attributes.overflow {
            LineOverflow::Ellipsis { width }
                if wrap == Wrap::None && attributes.ranges.is_empty() && spans.len() == 1 && weight < 600 =>
            {
                Some((width.max(0.0), Ellipsize::End(EllipsizeHeightLimit::Lines(1))))
            }
            _ => None,
        };
        let (elision, ellipsize) = if let Some((width, ellipsize)) = native_ellipsis {
            buffer.set_size(Some(width), None);
            buffer.set_ellipsize(ellipsize);
            (None, ellipsize)
        } else {
            // The ellipsis goes through the same buffer as the text it may cut, so
            // it is shaped first: once the text is in, the buffer is the only copy
            // of the lines the elision reads.
            let elision = ellipsis::prepare(buffer, font_system, attributes.overflow, std::slice::from_ref(&attrs));
            buffer.set_size(shaping_width(max_width), None);
            buffer.set_ellipsize(Ellipsize::None);
            (elision, Ellipsize::None)
        };
        buffer.set_wrap(wrap);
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
            self.metrics.line_height,
            font_system,
            &SourceSpans::single(text),
            elision.as_ref(),
            ellipsize,
            max_width,
            attributes.text_indent,
            attributes.text_align,
            |_, _| attributes.text_underline_offset,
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
        let rich: Vec<RichSpan<'_>> = spans
            .iter()
            .copied()
            .map(|span| {
                let mut r = RichSpan::from(span);
                r.word_break = match breaks.breaks {
                    LineBreaks::Clusters => WordBreak::BreakAll,
                    _ if breaks.keep_all => WordBreak::KeepAll,
                    _ => WordBreak::Normal,
                };
                r.overflow_wrap = if breaks.breaks == LineBreaks::OpportunitiesOrClusters {
                    OverflowWrap::BreakWord
                } else {
                    OverflowWrap::Normal
                };
                r.white_space = if breaks.breaks == LineBreaks::None {
                    WhiteSpace::Nowrap
                } else {
                    WhiteSpace::Normal
                };
                r.direction = direction;
                r
            })
            .collect();
        self.shape_rich_styled(
            font_system,
            &rich,
            RichShapingOptions {
                breaks,
                direction,
                overflow,
                text_align: TextAlign::Left,
                text_indent: 0.0,
            },
            max_width,
        )
    }

    pub fn shape_rich_styled(
        &mut self,
        font_system: &mut FontSystem,
        spans: &[RichSpan<'_>],
        options: RichShapingOptions,
        max_width: f32,
    ) -> ShapedText {
        if spans.is_empty() || !faces_available(font_system) {
            return empty_shape();
        }

        let buf_breaks = combined_breaks(spans, options.breaks);
        let needs_cluster_insert = buf_breaks != LineBreaks::Clusters;
        let span_broken: Vec<Option<PreparedText>> = spans
            .iter()
            .map(|rich| {
                if !rich.white_space.wraps() && buf_breaks != LineBreaks::None {
                    forbid_breaks(rich.span.text)
                } else if rich.word_break == WordBreak::KeepAll {
                    suppress_word_opportunities(rich.span.text)
                } else if needs_cluster_insert && rich.word_break == WordBreak::BreakAll {
                    allow_cluster_breaks(rich.span.text)
                } else {
                    None
                }
            })
            .collect();
        let after_breaks: Vec<&PreparedText> = spans
            .iter()
            .zip(&span_broken)
            .map(|(r, p)| p.as_ref().unwrap_or(r.span.text))
            .collect();
        let leveled = spans.iter().any(|rich| rich.bidi_level.is_some());
        let bidi_wrapped: Vec<Option<PreparedText>> = spans
            .iter()
            .zip(&after_breaks)
            .map(|(rich, text)| {
                (!leveled)
                    .then(|| direction::wrap_unicode_bidi(text, rich.direction, rich.unicode_bidi))
                    .flatten()
            })
            .collect();
        let after_bidi: Vec<&PreparedText> = after_breaks
            .iter()
            .zip(&bidi_wrapped)
            .map(|(text, wrapped)| wrapped.as_ref().unwrap_or(text))
            .collect();
        let directed: Vec<Option<PreparedText>> = if leveled {
            let levels: Vec<u8> = spans
                .iter()
                .map(|rich| rich.bidi_level.unwrap_or(u8::from(options.direction == Direction::Rtl)))
                .collect();
            direction::leveled_texts(&after_bidi, &levels, options.direction)
        } else {
            let mut lead = true;
            spans
                .iter()
                .zip(&after_bidi)
                .map(|(rich, text)| {
                    let directed = if rich.unicode_bidi == UnicodeBidi::Normal {
                        direction::directed_text(text, options.direction, lead)
                    } else {
                        None
                    };
                    lead &= text.is_empty();
                    directed
                })
                .collect()
        };
        let texts: Vec<&PreparedText> = after_bidi
            .iter()
            .zip(&directed)
            .map(|(text, dir)| dir.as_ref().unwrap_or(text))
            .collect();

        let chains: Vec<(Vec<crate::font_system::FamilyCandidate>, FontStyle)> = spans
            .iter()
            .map(|rich| {
                let chain = rich
                    .span
                    .family
                    .map(|name| font_system.resolve_family_chain(name, rich.span.weight, rich.span.style))
                    .unwrap_or_default();
                let primary = chain.first().map(|c| c.family.as_str());
                let style = font_system.select_style(primary, rich.span.style);
                (chain, style)
            })
            .collect();
        let mut rich_spans = Vec::with_capacity(spans.len());
        let mut span_attrs = Vec::with_capacity(spans.len());
        let mut meta_offsets: Vec<(usize, Option<f32>)> = Vec::with_capacity(spans.len());
        for ((rich, text), (chain, style)) in spans.iter().zip(&texts).zip(&chains) {
            let mut attrs = Attrs::new()
                .weight(Weight(rich.span.weight))
                .style(font_style_attribute(*style))
                .metadata(rich.span.metadata)
                .metrics(Metrics::new(rich.span.font_size, rich.span.line_height));
            attrs.text_decoration = METRIC_DECORATION;
            if let Some(first) = chain.first() {
                attrs = attrs.family(Family::Name(first.family.as_str()));
            }
            for (piece, fam) in split_family_runs(font_system, text.as_str(), chain, rich.span.weight) {
                let piece_attrs = match fam {
                    Some(name) => attrs.clone().family(Family::Name(name)),
                    None => attrs.clone(),
                };
                push_spacing_spans(
                    &mut rich_spans,
                    piece,
                    &piece_attrs,
                    rich.span.letter_spacing,
                    rich.span.word_spacing,
                    rich.span.font_size,
                );
            }
            meta_offsets.push((rich.span.metadata, rich.underline_offset));
            span_attrs.push(attrs);
        }
        let default = Attrs::new();
        let buffer = self
            .buffer
            .get_or_insert_with(|| Buffer::new(font_system.inner_mut(), buffer_metrics(self.metrics)));
        let elision = ellipsis::prepare(buffer, font_system, options.overflow, &span_attrs);
        buffer.set_size(shaping_width(max_width), None);
        buffer.set_wrap(wrap_mode(buf_breaks));
        buffer.set_ellipsize(Ellipsize::None);
        buffer.set_rich_text(rich_spans, &default, Shaping::Advanced, None);
        let sources = SourceSpans::concatenated(texts.iter().copied());
        collect_shape(
            buffer,
            self.metrics.line_height,
            font_system,
            &sources,
            elision.as_ref(),
            Ellipsize::None,
            max_width,
            options.text_indent,
            options.text_align,
            |_, glyph| {
                meta_offsets
                    .iter()
                    .find(|(m, _)| *m == glyph.metadata)
                    .and_then(|(_, off)| *off)
            },
        )
    }

    pub fn set_metrics(&mut self, _font_system: &mut FontSystem, font_size: f32, line_height: f32) {
        self.metrics = Metrics::new(font_size, line_height);
        self.buffer = None;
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

fn is_synthetic_marker(character: char) -> bool {
    is_word_joiner(character) || is_direction_mark(character) || character == '\u{200B}'
}

fn spacing_of(character: char) -> Spacing {
    if is_synthetic_marker(character) {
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
    let mut current = text.chars().next().map(spacing_of).unwrap_or(Spacing::Letter);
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
    !cluster.is_empty() && cluster.chars().all(is_synthetic_marker)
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
        raster_mode: crate::atlas::GlyphRasterMode::Smooth,
        ranges: Vec::new(),
    }
}

fn combined_breaks(spans: &[RichSpan<'_>], fallback: BreakPolicy) -> LineBreaks {
    let any_wraps = spans.iter().any(|s| s.white_space.wraps());
    if !any_wraps {
        return fallback.breaks;
    }
    if spans
        .iter()
        .all(|s| s.white_space.wraps() && s.word_break == WordBreak::BreakAll)
    {
        return LineBreaks::Clusters;
    }
    if spans.iter().any(|s| {
        s.white_space.wraps()
            && (matches!(s.overflow_wrap, OverflowWrap::BreakWord | OverflowWrap::Anywhere)
                || s.word_break == WordBreak::BreakAll)
    }) {
        return LineBreaks::OpportunitiesOrClusters;
    }
    LineBreaks::Opportunities
}

#[allow(clippy::too_many_arguments)]
fn collect_shape(
    buffer: &mut Buffer,
    default_line_height: f32,
    font_system: &mut FontSystem,
    sources: &SourceSpans<'_>,
    elision: Option<&Elision>,
    ellipsize: Ellipsize,
    max_width: f32,
    text_indent: f32,
    text_align: TextAlign,
    underline_offset: impl Fn(usize, &ShapedGlyph) -> Option<f32>,
) -> ShapedText {
    let line_starts = sources.buffer_line_starts(buffer);
    let mut lines = Vec::new();
    let mut total_width: f32 = 0.0;
    let mut total_height: f32 = 0.0;

    let paragraphs = crate::synthesis::layout_buffer(buffer, font_system, text_indent, ellipsize);
    for (source_line, (paragraph, source)) in paragraphs.into_iter().zip(&buffer.lines).enumerate() {
        let paragraph_lines = paragraph.lines.len();
        for (line_idx, run) in paragraph.lines.into_iter().enumerate() {
            let is_last_in_paragraph = line_idx + 1 == paragraph_lines;
            let line_height = run.line_height_opt.unwrap_or(default_line_height);
            let line_top = total_height;
            let glyph_height = run.max_ascent + run.max_descent;
            let centering_offset = (line_height - glyph_height) / 2.0;
            let line_y = line_top + centering_offset + run.max_ascent;
            let line_start = line_starts.get(source_line).copied().unwrap_or(0);
            let source_len = source.text().len();
            let mut raw_span_metrics = vec![None; run.glyphs.len()];
            for span in &run.decorations {
                let metrics = decoration::FaceMetrics::from_span(span);
                let end = span.glyph_range.end.min(raw_span_metrics.len());
                for slot in &mut raw_span_metrics[span.glyph_range.start.min(end)..end] {
                    *slot = Some(metrics);
                }
            }
            let mut glyphs = Vec::new();
            let mut span_metrics = Vec::new();
            let mut is_sep = Vec::new();

            for (raw_idx, glyph) in run.glyphs.iter().enumerate() {
                let cluster = source.text().get(glyph.start..glyph.end).unwrap_or_default();
                let is_native_ellipsis = ellipsize != Ellipsize::None && glyph.start == glyph.end && source_len > 0;
                // A joiner is this crate's own line-break tailoring and a direction
                // mark its own reading of `direction`, not authored text. They shape
                // to zero-width glyphs, and letting those glyphs out would give
                // selection, caret movement and the atlas clusters the author never
                // wrote.
                if !is_native_ellipsis && is_inserted(cluster) {
                    continue;
                }
                let resolved = if is_native_ellipsis {
                    sources.resolve(line_start + glyph.start..line_start + source_len)
                } else {
                    sources.resolve(line_start + glyph.start..line_start + glyph.end)
                };
                if glyph.glyph_id == 0 {
                    font_system.report_missing_glyph(glyph.font_id, resolved.text().unwrap_or(cluster));
                }
                let sep = !cluster.is_empty() && cluster.chars().all(is_word_separator);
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
                    source_start: resolved.range.start,
                    source_end: resolved.range.end,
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
                    sdf_px_range: 0.0,
                    stroke: GlyphQuad::default(),
                };
                glyphs.push(shaped);
                span_metrics.push(raw_span_metrics[raw_idx]);
                is_sep.push(sep);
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
                ascent: run.max_ascent,
                descent: run.max_descent,
            };
            let mut line_width = run.w;
            if source_line == 0 && line_idx == 0 {
                line_width = apply_first_line_indent(&mut line, line_width, text_indent);
            }
            let elided = elision.and_then(|e| e.elide_line(&mut line, line_width));
            if let Some(elided_width) = elided {
                line_width = elided_width;
            } else if text_align == TextAlign::Justify && !is_last_in_paragraph {
                let justify_target = if line.rtl && source_line == 0 && line_idx == 0 && max_width.is_finite() {
                    (max_width - text_indent).max(0.0)
                } else {
                    max_width
                };
                if let Some(justified_width) = justify_shaped_line(&mut line, justify_target, |idx| is_sep[idx]) {
                    line_width = justified_width;
                }
            }
            // The rules follow the glyphs that survived the cut, so they are placed
            // after it rather than over text an ellipsis replaced.
            line.decorations = if elided.is_some() {
                decoration::line_runs_with_offsets(&line.glyphs, line_y, font_system, &underline_offset)
            } else {
                decoration::line_runs_from_span_metrics(
                    &line.glyphs,
                    &span_metrics,
                    line_y,
                    font_system,
                    &underline_offset,
                )
            };
            total_width = total_width.max(line_width);
            lines.push(line);
        }
    }

    ShapedText {
        lines,
        width: total_width,
        height: total_height,
        stroke_width: 0.0,
        raster_mode: crate::atlas::GlyphRasterMode::Smooth,
        ranges: Vec::new(),
    }
}

#[cfg(test)]
#[path = "tests/shaper/mod.rs"]
mod tests;
