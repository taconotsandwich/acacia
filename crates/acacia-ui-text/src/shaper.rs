use std::sync::atomic::{AtomicBool, Ordering};

use cosmic_text::{Attrs, Buffer, Family, Metrics, Shaping, Weight};

use crate::font_system::FontSystem;
use crate::prepared_text::PreparedText;
use crate::shaped_text::{ShapedGlyph, ShapedLine, ShapedText};
use crate::source_spans::SourceSpans;

#[derive(Clone, Copy, Debug)]
pub struct ShapingSpan<'a> {
    pub text: &'a PreparedText,
    pub family: Option<&'a str>,
    pub font_size: f32,
    pub line_height: f32,
    pub weight: u16,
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

        let mut attrs = Attrs::new();
        let resolved_family = attributes
            .family
            .and_then(|name| font_system.resolve_family_name(name));
        if let Some(name) = resolved_family.as_deref() {
            attrs = attrs.family(Family::Name(name));
        }
        if let Some(w) = attributes.weight {
            attrs = attrs.weight(Weight(w));
        }
        let font_size = self.metrics.font_size;
        let uniform = with_tracking(attrs.clone(), attributes.letter_spacing, font_size);
        // Only a text that has separators to widen pays for the split; every
        // other text keeps the single-attribute path it had before word spacing
        // existed, which also keeps its trailing blank line.
        let mut spans = Vec::new();
        if separates_words(text.as_str(), attributes.word_spacing) {
            push_spacing_spans(
                &mut spans,
                text.as_str(),
                &attrs,
                attributes.letter_spacing,
                attributes.word_spacing,
                font_size,
            );
        }

        let buffer = self
            .buffer
            .get_or_insert_with(|| Buffer::new(font_system.inner_mut(), self.metrics));
        buffer.set_size(Some(max_width), None);
        if spans.is_empty() {
            buffer.set_text(text.as_str(), &uniform, Shaping::Advanced, None);
        } else {
            buffer.set_rich_text(spans, &uniform, Shaping::Advanced, None);
        }
        buffer.shape_until_scroll(font_system.inner_mut(), false);

        collect_shape(buffer, font_system, &SourceSpans::single(text))
    }

    pub fn shape_rich(
        &mut self,
        font_system: &mut FontSystem,
        spans: &[ShapingSpan<'_>],
        max_width: f32,
    ) -> ShapedText {
        if spans.is_empty() || !faces_available(font_system) {
            return empty_shape();
        }

        let resolved_families: Vec<Option<String>> = spans
            .iter()
            .map(|span| {
                span.family
                    .and_then(|name| font_system.resolve_family_name(name))
            })
            .collect();
        let mut rich_spans = Vec::with_capacity(spans.len());
        for (span, family) in spans.iter().zip(&resolved_families) {
            let mut attrs = Attrs::new()
                .weight(Weight(span.weight))
                .metadata(span.metadata)
                .metrics(Metrics::new(span.font_size, span.line_height));
            if let Some(name) = family.as_deref() {
                attrs = attrs.family(Family::Name(name));
            }
            push_spacing_spans(
                &mut rich_spans,
                span.text.as_str(),
                &attrs,
                span.letter_spacing,
                span.word_spacing,
                span.font_size,
            );
        }
        let default = Attrs::new();
        let buffer = self
            .buffer
            .get_or_insert_with(|| Buffer::new(font_system.inner_mut(), self.metrics));
        buffer.set_size(Some(max_width), None);
        buffer.set_rich_text(rich_spans, &default, Shaping::Advanced, None);
        buffer.shape_until_scroll(font_system.inner_mut(), false);

        let sources = SourceSpans::concatenated(spans.iter().map(|span| span.text));
        collect_shape(buffer, font_system, &sources)
    }

    pub fn set_metrics(&mut self, font_system: &mut FontSystem, font_size: f32, line_height: f32) {
        let metrics = Metrics::new(font_size, line_height);
        self.metrics = metrics;
        let Some(buffer) = self.buffer.as_mut() else {
            return;
        };
        buffer.set_metrics(metrics);
        // 0.12's `Buffer::set_metrics` relaid out eagerly; 0.19 only marks the
        // buffer dirty, so reshape here to keep `layout_runs` valid without a
        // follow-up `shape` call.
        buffer.shape_until_scroll(font_system.inner_mut(), false);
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

/// Whether word spacing changes anything for `text`: it takes a non-zero value
/// and at least one separator to land on.
fn separates_words(text: &str, word_spacing: f32) -> bool {
    word_spacing != 0.0 && text.chars().any(is_word_separator)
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
/// prepared offsets to source offsets is untouched. With no word spacing this
/// pushes one span for the whole text, and Cosmic Text drops spans that match
/// the default attributes, so unspaced text shapes exactly as it did before.
fn push_spacing_spans<'s, 'a>(
    out: &mut Vec<(&'s str, Attrs<'a>)>,
    text: &'s str,
    attrs: &Attrs<'a>,
    letter_spacing: f32,
    word_spacing: f32,
    font_size: f32,
) {
    let uniform = with_tracking(attrs.clone(), letter_spacing, font_size);
    if word_spacing == 0.0 {
        out.push((text, uniform));
        return;
    }

    let separated = with_tracking(attrs.clone(), letter_spacing + word_spacing, font_size);
    let start = out.len();
    let mut run = 0;
    for (offset, character) in text.char_indices() {
        if !is_word_separator(character) {
            continue;
        }
        if offset > run {
            out.push((&text[run..offset], uniform.clone()));
        }
        run = offset + character.len_utf8();
        out.push((&text[offset..run], separated.clone()));
    }
    if run < text.len() || out.len() == start {
        out.push((&text[run..], uniform));
    }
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
    }
}

fn collect_shape(
    buffer: &Buffer,
    font_system: &mut FontSystem,
    sources: &SourceSpans<'_>,
) -> ShapedText {
    let line_starts = sources.buffer_line_starts(buffer);
    let mut lines = Vec::new();
    let mut total_width: f32 = 0.0;
    let mut total_height: f32 = 0.0;

    for run in buffer.layout_runs() {
        let line_y = run.line_y;
        let line_top = run.line_top;
        let line_height = run.line_height;
        let line_start = line_starts.get(run.line_i).copied().unwrap_or(0);
        let mut glyphs = Vec::new();

        for glyph in run.glyphs.iter() {
            let source = sources.resolve(line_start + glyph.start..line_start + glyph.end);
            if glyph.glyph_id == 0 {
                let cluster = source
                    .text()
                    .or_else(|| run.text.get(glyph.start..glyph.end))
                    .unwrap_or_default();
                font_system.report_missing_glyph(glyph.font_id, cluster);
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
            };
            glyphs.push(shaped);
        }

        total_width = total_width.max(run.line_w);
        total_height = total_height.max(line_top + line_height);

        lines.push(ShapedLine {
            glyphs,
            source_line: run.line_i,
            rtl: run.rtl,
            top: line_top,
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

#[cfg(test)]
#[path = "tests/shaper/mod.rs"]
mod tests;
