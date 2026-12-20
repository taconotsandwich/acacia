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

use acacia_ui_style::FontStyle;
use acacia_ui_style::units::{FontMetrics, FontUnitMetrics};
use cosmic_text::fontdb;
use hashbrown::HashMap;

use crate::font_system::{CustomFaceMap, family_chain, font_style_attribute};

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
