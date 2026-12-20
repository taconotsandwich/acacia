//! What `ch` and `ex` measure in the fonts a [`FontSystem`](crate::FontSystem)
//! holds.
//!
//! The style cascade asks for the metrics of an element's first available
//! font: the first family of its `font-family` list that a face answers, or
//! the sans-serif family text falls back to when none does, at its weight and
//! slant (CSS Values 4 § 6.1.1). `ch` is the advance of that font's `0` and
//! `ex` its x-height; a font that states neither leaves the cascade its
//! half-em fallback.

use std::sync::{Arc, Mutex, PoisonError};

use crate::FontStyle;
use cosmic_text::fontdb;
use hashbrown::HashMap;

use crate::font_system::{CustomFaceMap, family_chain, font_style_attribute};

/// What `ch` and `ex` measure in one font, and the vertical metrics its
/// inline boxes are laid out with, each as a fraction of its em.
///
/// A font that does not state one leaves it `None`: `ch` and `ex` are then
/// the half em CSS Values 4 § 6.1.1 assumes when the font cannot say, and
/// layout falls back for the others.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FontUnitMetrics {
    /// The advance of the `0` (U+0030) glyph, which one `ch` is.
    pub zero_advance: Option<f32>,
    /// The x-height, which one `ex` is.
    pub x_height: Option<f32>,
    /// How far the font rises above the baseline: the top of an inline
    /// box's content area (CSS 2.1 §10.6.1).
    pub ascent: Option<f32>,
    /// How far the font drops below the baseline, as a positive distance:
    /// the bottom of an inline box's content area.
    pub descent: Option<f32>,
    /// The gap the font asks for between lines.
    pub line_gap: Option<f32>,
}

/// The fraction of an em `ch` and `ex` stand for when the font gives none.
const FONT_UNIT_FALLBACK: f32 = 0.5;

/// The line height in ems `normal` stands for when the font states no
/// vertical metrics.
const NORMAL_LINE_HEIGHT_FALLBACK: f32 = 1.2;

impl FontUnitMetrics {
    /// One `ch`, in ems.
    pub fn ch(self) -> f32 {
        self.zero_advance.unwrap_or(FONT_UNIT_FALLBACK)
    }

    /// One `ex`, in ems.
    pub fn ex(self) -> f32 {
        self.x_height.unwrap_or(FONT_UNIT_FALLBACK)
    }

    /// What `line-height: normal` is worth, in ems: the font's ascent, descent
    /// and line gap, or 1.2 when it states no ascent and descent.
    pub fn normal_line_height(self) -> f32 {
        match (self.ascent, self.descent) {
            (Some(ascent), Some(descent)) => ascent + descent + self.line_gap.unwrap_or(0.0),
            _ => NORMAL_LINE_HEIGHT_FALLBACK,
        }
    }
}

/// Where the cascade finds the `ch` and `ex` of an element's first available
/// font.
///
/// The style engine knows an element's `font-family`, `font-weight` and
/// `font-style` but holds no fonts; whoever does answers through this. `()`
/// knows no font, so it answers every query with the fallback.
pub trait FontMetrics {
    /// The metrics of the first available font of `family` at `weight` and
    /// `style`.
    fn unit_metrics(&self, family: &str, weight: u16, style: FontStyle) -> FontUnitMetrics;
}

impl FontMetrics for () {
    fn unit_metrics(&self, _family: &str, _weight: u16, _style: FontStyle) -> FontUnitMetrics {
        FontUnitMetrics::default()
    }
}

/// The fonts of a [`FontSystem`](crate::FontSystem) as they stood when
/// [`FontSystem::metrics_source`](crate::FontSystem::metrics_source) was asked,
/// measured for `ch` and `ex` on demand.
///
/// A snapshot, so a style pass reads it without borrowing the font system.
/// Clones share one set of fonts and the measurements taken in it, and
/// [`FontMetricsSource::same_fonts`] says whether two are that set. The
/// default holds no font and answers every query with nothing measured.
#[derive(Clone, Default)]
pub struct FontMetricsSource(Arc<Fonts>);

/// What each `font-family` list measured, by its weight and slant.
type Measured = HashMap<String, HashMap<(u16, FontStyle), FontUnitMetrics>>;

#[derive(Default)]
struct Fonts {
    db: fontdb::Database,
    custom_db: fontdb::Database,
    custom_faces: CustomFaceMap,
    measured: Mutex<Measured>,
}

impl FontMetricsSource {
    pub(crate) fn new(db: fontdb::Database, custom_db: fontdb::Database, custom_faces: CustomFaceMap) -> Self {
        Self(Arc::new(Fonts {
            db,
            custom_db,
            custom_faces,
            measured: Mutex::new(HashMap::new()),
        }))
    }

    /// Whether both are the same snapshot, so every query answers alike.
    pub fn same_fonts(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// How many faces the snapshot holds.
    pub(crate) fn face_count(&self) -> usize {
        self.0.db.len()
    }

    fn measure(&self, family: &str, weight: u16, style: FontStyle) -> FontUnitMetrics {
        let fonts = &self.0;
        let chain = family_chain(&fonts.db, &fonts.custom_db, &fonts.custom_faces, family, weight, style);
        let id = if let Some(id) = chain
            .first()
            .and_then(|candidate| candidate.face_ids.as_deref())
            .and_then(|ids| ids.first().copied())
        {
            Some(id)
        } else {
            let first = match chain.first() {
                Some(candidate) => fontdb::Family::Name(&candidate.family),
                None => fontdb::Family::SansSerif,
            };
            let query = fontdb::Query {
                families: &[first],
                weight: fontdb::Weight(weight),
                stretch: fontdb::Stretch::Normal,
                style: font_style_attribute(style),
            };
            fonts.db.query(&query)
        };
        id.and_then(|id| fonts.db.with_face_data(id, face_unit_metrics))
            .flatten()
            .unwrap_or_default()
    }
}

impl FontMetrics for FontMetricsSource {
    fn unit_metrics(&self, family: &str, weight: u16, style: FontStyle) -> FontUnitMetrics {
        let key = (weight, style);
        let measured = |measured: &Measured| measured.get(family).and_then(|by_face| by_face.get(&key)).copied();
        if let Some(metrics) = measured(&self.0.measured.lock().unwrap_or_else(PoisonError::into_inner)) {
            return metrics;
        }
        let metrics = self.measure(family, weight, style);
        self.0
            .measured
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry_ref(family)
            .or_default()
            .insert(key, metrics);
        metrics
    }
}

/// The `0` advance and x-height of face `index` in `data`, each in ems.
fn face_unit_metrics(data: &[u8], index: u32) -> Option<FontUnitMetrics> {
    let font = swash::FontRef::from_index(data, index as usize)?;
    let metrics = font.metrics(&[]);
    let em = f32::from(metrics.units_per_em);
    if em <= 0.0 {
        return None;
    }
    let zero = font.charmap().map('0');
    let zero_advance = (zero != 0)
        .then(|| font.glyph_metrics(&[]).advance_width(zero) / em)
        .filter(|advance| *advance > 0.0);
    let x_height = (metrics.x_height > 0.0).then(|| metrics.x_height / em);
    let ascent = (metrics.ascent + metrics.descent > 0.0).then(|| metrics.ascent / em);
    let descent = ascent.map(|_| metrics.descent / em);
    let line_gap = ascent.map(|_| metrics.leading / em);
    Some(FontUnitMetrics {
        zero_advance,
        x_height,
        ascent,
        descent,
        line_gap,
    })
}

#[cfg(test)]
#[path = "tests/font_metrics/mod.rs"]
mod tests;
