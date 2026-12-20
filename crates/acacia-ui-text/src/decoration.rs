//! Where the rules of `text-decoration` sit, which is a question the font
//! answers.
//!
//! A face states where its underline and its strikeout go and how thick they
//! are, and how far its ascender reaches, which is where an overline goes. Those
//! are the only numbers that make a rule line up with the text it marks, so the
//! rules are placed from them here, next to the shaping that produced the
//! glyphs, and never guessed from the line box.
//!
//! Placement happens for every shaped line whether or not anything asked for a
//! rule: which rules to draw, in what colour, and how thick is a paint decision
//! that must never reshape the text.

use cosmic_text::{DecorationSpan, fontdb};

use crate::font_system::FontSystem;
use crate::shaped_text::ShapedGlyph;

/// The rules one run of glyphs draws, in the coordinates of the shape the run
/// belongs to.
///
/// A run is a maximal stretch of glyphs on one line sharing a face, a weight, a
/// font size, and a rich-text span. That is exactly as far as one rule may run:
/// a rule follows the metrics of the font it decorates, so text that changes
/// font mid-line changes rule with it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DecorationRun {
    /// The rich-text span this run belongs to.
    pub metadata: usize,
    /// Left edge of the run.
    pub x: f32,
    /// Width of the run, which is the length of every rule it draws.
    pub width: f32,
    /// Top edge of the underline, from the shape's own origin.
    pub underline_top: f32,
    /// Top edge of the line-through.
    pub line_through_top: f32,
    /// Top edge of the overline, which sits at the ascender.
    pub overline_top: f32,
    /// The underline's thickness as the font states it. The overline takes it
    /// too: a font states no thickness of its own for a rule it has no metric
    /// for, and an overline that differed from the underline under it would
    /// read as a different kind of mark.
    pub underline_thickness: f32,
    /// The strikeout's thickness as the font states it.
    pub line_through_thickness: f32,
}

/// One face's decoration metrics, as fractions of the em.
#[derive(Clone, Copy)]
pub(crate) struct FaceMetrics {
    /// Offsets from the baseline to the top of each rule, positive upwards, as
    /// the font tables state them.
    underline_offset: f32,
    strikeout_offset: f32,
    ascent: f32,
    underline_thickness: f32,
    strikeout_thickness: f32,
}

impl FaceMetrics {
    pub(crate) fn from_span(span: &DecorationSpan) -> Self {
        Self {
            underline_offset: span.data.underline_metrics.offset,
            strikeout_offset: span.data.strikethrough_metrics.offset,
            ascent: span.data.ascent,
            underline_thickness: span.data.underline_metrics.thickness,
            strikeout_thickness: span.data.strikethrough_metrics.thickness,
        }
    }
}

/// What a face that states no underline or strikeout of its own falls back to.
/// These are the values Cosmic Text uses for the same gap, so a rule drawn here
/// lands where one drawn by the shaper's own decoration path would.
const FALLBACK_UNDERLINE_OFFSET: f32 = -0.125;
const FALLBACK_STRIKEOUT_OFFSET: f32 = 0.3;
const FALLBACK_THICKNESS: f32 = 1.0 / 14.0;

/// The glyph properties that decide which rule a glyph belongs to.
#[derive(Clone, Copy, PartialEq)]
struct RunKey {
    font_id: fontdb::ID,
    font_weight: fontdb::Weight,
    font_size: f32,
    metadata: usize,
    underline_offset_bits: Option<u32>,
}

impl RunKey {
    fn of(glyph: &ShapedGlyph, underline_offset_bits: Option<u32>) -> Self {
        Self {
            font_id: glyph.font_id,
            font_weight: glyph.font_weight,
            font_size: glyph.font_size,
            metadata: glyph.metadata,
            underline_offset_bits,
        }
    }
}

/// Place the rules of one line's glyphs, which must be in visual order, against
/// a baseline `baseline` below the shape's origin.
///
/// A glyph whose face cannot be read draws no rule: it rasterizes nothing
/// either, so there is no text under it to mark.
pub fn line_runs(glyphs: &[ShapedGlyph], baseline: f32, font_system: &mut FontSystem) -> Vec<DecorationRun> {
    line_runs_with_offsets(glyphs, baseline, font_system, |_, _| None)
}

/// Like [`line_runs`], applying an optional per-run resolved `text-underline-offset`
/// (in logical pixels downward from the baseline) instead of font metrics.
pub fn line_runs_with_offsets(
    glyphs: &[ShapedGlyph],
    baseline: f32,
    font_system: &mut FontSystem,
    underline_offset: impl Fn(usize, &ShapedGlyph) -> Option<f32>,
) -> Vec<DecorationRun> {
    let mut cached: Option<(RunKey, Option<FaceMetrics>)> = None;
    line_runs_from_metrics(
        glyphs,
        baseline,
        |_, key| match cached {
            Some((cached_key, face)) if cached_key == key => face,
            _ => {
                let face = face_metrics(font_system, key);
                cached = Some((key, face));
                face
            }
        },
        underline_offset,
    )
}

/// Place decoration runs from per-glyph `cosmic-text` [`DecorationSpan`]
/// metrics, indexed alongside `glyphs`.
pub(crate) fn line_runs_from_span_metrics(
    glyphs: &[ShapedGlyph],
    span_metrics: &[Option<FaceMetrics>],
    baseline: f32,
    font_system: &mut FontSystem,
    underline_offset: impl Fn(usize, &ShapedGlyph) -> Option<f32>,
) -> Vec<DecorationRun> {
    line_runs_from_metrics(
        glyphs,
        baseline,
        |glyph_idx, key| {
            span_metrics
                .get(glyph_idx)
                .copied()
                .flatten()
                .or_else(|| face_metrics(font_system, key))
        },
        underline_offset,
    )
}

fn line_runs_from_metrics(
    glyphs: &[ShapedGlyph],
    baseline: f32,
    mut resolve_metrics: impl FnMut(usize, RunKey) -> Option<FaceMetrics>,
    underline_offset: impl Fn(usize, &ShapedGlyph) -> Option<f32>,
) -> Vec<DecorationRun> {
    let mut runs: Vec<DecorationRun> = Vec::new();
    let mut open: Option<RunKey> = None;

    for (glyph_idx, glyph) in glyphs.iter().enumerate() {
        let custom_offset = underline_offset(glyph_idx, glyph);
        let key = RunKey::of(glyph, custom_offset.map(f32::to_bits));
        if open == Some(key) {
            let run = runs.last_mut().expect("an open run was pushed");
            let start = run.x.min(glyph.layout_x);
            let end = (run.x + run.width).max(glyph.layout_x + glyph.advance_width);
            run.x = start;
            run.width = end - start;
            continue;
        }

        let Some(face) = resolve_metrics(glyph_idx, key) else {
            open = None;
            continue;
        };
        open = Some(key);
        let em = glyph.font_size;
        let underline_top = match custom_offset {
            Some(offset_px) => baseline + offset_px,
            None => baseline - face.underline_offset * em,
        };
        runs.push(DecorationRun {
            metadata: glyph.metadata,
            x: glyph.layout_x,
            width: glyph.advance_width,
            underline_top,
            line_through_top: baseline - face.strikeout_offset * em,
            overline_top: baseline - face.ascent * em,
            underline_thickness: face.underline_thickness * em,
            line_through_thickness: face.strikeout_thickness * em,
        });
    }

    runs
}

/// The decoration metrics of the face `key` names, or `None` when the face
/// cannot be read or states no em to scale by.
fn face_metrics(font_system: &mut FontSystem, key: RunKey) -> Option<FaceMetrics> {
    let font = font_system.inner_mut().get_font(key.font_id, key.font_weight)?;
    let metrics = font.metrics();
    let units_per_em = f32::from(metrics.units_per_em);
    if units_per_em <= 0.0 {
        return None;
    }
    Some(FaceMetrics {
        underline_offset: metrics
            .underline
            .map_or(FALLBACK_UNDERLINE_OFFSET, |rule| rule.offset / units_per_em),
        strikeout_offset: metrics
            .strikeout
            .map_or(FALLBACK_STRIKEOUT_OFFSET, |rule| rule.offset / units_per_em),
        ascent: metrics.ascent / units_per_em,
        underline_thickness: metrics
            .underline
            .map_or(FALLBACK_THICKNESS, |rule| rule.thickness / units_per_em),
        strikeout_thickness: metrics
            .strikeout
            .map_or(FALLBACK_THICKNESS, |rule| rule.thickness / units_per_em),
    })
}
