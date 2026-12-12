use acacia_ecs::Resource;
use acacia_ui_style::FontStyle;
use hashbrown::{HashMap, HashSet};

use crate::font_metrics::FontMetricsSource;

#[cfg(feature = "embedded-font")]
const JETBRAINS_MONO: &[u8] = include_bytes!("../fonts/JetBrainsMono-Regular.ttf");
const MAX_MISSING_GLYPH_DIAGNOSTICS: usize = 128;
const MAX_MISSING_STYLE_DIAGNOSTICS: usize = 64;

/// The Cosmic Text shaping attribute `style` asks for.
pub(crate) fn font_style_attribute(style: FontStyle) -> cosmic_text::Style {
    match style {
        FontStyle::Normal => cosmic_text::Style::Normal,
        FontStyle::Italic => cosmic_text::Style::Italic,
        FontStyle::Oblique => cosmic_text::Style::Oblique,
    }
}

/// The slant a registered face is drawn in.
pub(crate) fn font_style_of_face(style: cosmic_text::Style) -> FontStyle {
    match style {
        cosmic_text::Style::Normal => FontStyle::Normal,
        cosmic_text::Style::Italic => FontStyle::Italic,
        cosmic_text::Style::Oblique => FontStyle::Oblique,
    }
}

/// The slants `style` is set in instead when no face is drawn in it.
fn font_style_substitutes(style: FontStyle) -> [FontStyle; 2] {
    match style {
        FontStyle::Normal => [FontStyle::Oblique, FontStyle::Italic],
        FontStyle::Italic => [FontStyle::Oblique, FontStyle::Normal],
        FontStyle::Oblique => [FontStyle::Italic, FontStyle::Normal],
    }
}

/// Whether `style` is a slant, which a shaper can synthesize from an upright
/// face when no face is drawn in it.
fn font_style_is_slanted(style: FontStyle) -> bool {
    matches!(style, FontStyle::Italic | FontStyle::Oblique)
}

/// The slants the faces registered under one family are drawn in.
#[derive(Clone, Copy, Debug, Default)]
struct FaceStyles {
    normal: bool,
    italic: bool,
    oblique: bool,
}

impl FaceStyles {
    fn insert(&mut self, style: FontStyle) {
        match style {
            FontStyle::Normal => self.normal = true,
            FontStyle::Italic => self.italic = true,
            FontStyle::Oblique => self.oblique = true,
        }
    }

    fn has(self, style: FontStyle) -> bool {
        match style {
            FontStyle::Normal => self.normal,
            FontStyle::Italic => self.italic,
            FontStyle::Oblique => self.oblique,
        }
    }

    fn is_empty(self) -> bool {
        !(self.normal || self.italic || self.oblique)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct RegisteredFontFace {
    actual_family: String,
    weight: u16,
    style: FontStyle,
    ids: Vec<cosmic_text::fontdb::ID>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FamilyCandidate {
    pub(crate) family: String,
    pub(crate) face_ids: Option<Vec<cosmic_text::fontdb::ID>>,
}

pub struct FontSystem {
    inner: cosmic_text::FontSystem,
    pending_fonts: bool,
    custom_faces: HashMap<String, Vec<RegisteredFontFace>>,
    reported_missing_glyphs: HashSet<(cosmic_text::fontdb::ID, String)>,
    reported_missing_styles: HashSet<(String, FontStyle)>,
    /// The last snapshot [`FontSystem::metrics_source`] took, handed out
    /// again until the faces change.
    metrics_source: std::sync::Mutex<Option<FontMetricsSource>>,
}

impl Resource for FontSystem {}

impl FontSystem {
    pub fn new() -> Self {
        // `db` is only mutated when a font is embedded; the empty-database path
        // leaves it untouched.
        #[cfg_attr(not(feature = "embedded-font"), allow(unused_mut))]
        let mut db = cosmic_text::fontdb::Database::new();
        #[cfg(feature = "embedded-font")]
        {
            db.load_font_data(JETBRAINS_MONO.to_vec());
            db.set_monospace_family("JetBrains Mono");
            db.set_sans_serif_family("JetBrains Mono");
            db.set_serif_family("JetBrains Mono");
            db.set_cursive_family("JetBrains Mono");
            db.set_fantasy_family("JetBrains Mono");
        }

        let locale = String::from("en-US");
        Self {
            inner: cosmic_text::FontSystem::new_with_locale_and_db(locale, db),
            pending_fonts: false,
            custom_faces: HashMap::new(),
            reported_missing_glyphs: HashSet::new(),
            reported_missing_styles: HashSet::new(),
            metrics_source: std::sync::Mutex::new(None),
        }
    }

    pub fn inner(&self) -> &cosmic_text::FontSystem {
        &self.inner
    }

    pub fn inner_mut(&mut self) -> &mut cosmic_text::FontSystem {
        &mut self.inner
    }

    /// Returns true when pending font loads settle and cached diagnostics need reevaluation.
    pub fn set_pending_fonts(&mut self, pending: bool) -> bool {
        let settled = self.pending_fonts && !pending;
        self.pending_fonts = pending;
        settled
    }

    pub fn register_font_data(&mut self, data: Vec<u8>) -> bool {
        let before = self.face_count();
        self.inner.db_mut().load_font_data(data);
        let added = self.face_count() > before;
        if added {
            self.reported_missing_glyphs.clear();
            self.reported_missing_styles.clear();
        }
        added
    }

    /// Registers font data under an authored `@font-face` family alias and descriptor.
    pub fn register_font_face(&mut self, family: &str, weight: u16, style: FontStyle, data: Vec<u8>) -> bool {
        let alias = normalize_family_name(family);
        if alias.is_empty() || data.is_empty() {
            return false;
        }
        let existing: HashSet<cosmic_text::fontdb::ID> = self.inner.db().faces().map(|face| face.id).collect();
        self.inner.db_mut().load_font_data(data);
        let mut new_ids = Vec::new();
        let mut actual_family = None;
        for face in self.inner.db().faces() {
            if !existing.contains(&face.id) {
                new_ids.push(face.id);
                if actual_family.is_none() {
                    actual_family = face.families.first().map(|(name, _)| name.clone());
                }
            }
        }
        let Some(actual_family) = actual_family.filter(|_| !new_ids.is_empty()) else {
            return false;
        };
        self.custom_faces
            .entry(family_match_key(alias))
            .or_default()
            .push(RegisteredFontFace {
                actual_family,
                weight,
                style,
                ids: new_ids,
            });
        self.reported_missing_glyphs.clear();
        self.reported_missing_styles.clear();
        true
    }

    pub fn resolve_family_name(&self, css_family: &str) -> Option<String> {
        self.resolve_family_chain(css_family, 400, FontStyle::Normal)
            .into_iter()
            .next()
            .map(|candidate| candidate.family)
    }

    pub(crate) fn resolve_family_chain(&self, css_family: &str, weight: u16, style: FontStyle) -> Vec<FamilyCandidate> {
        family_chain(self.inner.db(), &self.custom_faces, css_family, weight, style)
    }

    /// The fonts this system holds, measured for `ch` and `ex`.
    ///
    /// The answer is a snapshot that a style pass reads without borrowing the
    /// system. Asked again while the system holds the same faces it is the same
    /// snapshot, so measurements already taken are kept; once a face is added
    /// it is a new one.
    pub fn metrics_source(&self) -> FontMetricsSource {
        let mut cached = self
            .metrics_source
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let faces = self.inner.db().len();
        if let Some(source) = cached.as_ref().filter(|source| source.face_count() == faces) {
            return source.clone();
        }
        let source = FontMetricsSource::new(self.inner.db().clone(), self.custom_faces.clone());
        *cached = Some(source.clone());
        source
    }

    pub(crate) fn candidate_covers_char(&mut self, candidate: &FamilyCandidate, ch: char, weight: u16) -> bool {
        let ids: Vec<cosmic_text::fontdb::ID> = match &candidate.face_ids {
            Some(ids) => ids.clone(),
            None => self
                .inner
                .db()
                .faces()
                .filter(|face| face.families.iter().any(|(name, _)| name == &candidate.family))
                .map(|face| face.id)
                .collect(),
        };
        for id in ids {
            if let Some(font) = self.inner.get_font(id, cosmic_text::Weight(weight))
                && font.as_swash().charmap().map(ch) != 0
            {
                return true;
            }
        }
        false
    }

    /// The slant a text asking for `requested` in `family` is actually set in.
    ///
    /// `family` is the name [`FontSystem::resolve_family_name`] resolved, or
    /// `None` for the family a text with no family of its own falls back to. A
    /// family that ships a face in the requested slant is set in it. One that
    /// does not is answered from [`FontStyle::substitutes`] rather than from
    /// whichever face the database happens to enumerate first, so the same
    /// document sets in the same faces on every machine, and the substitution
    /// is reported once.
    ///
    /// A slanted request that no face in the family answers keeps the request:
    /// the shaper synthesizes the slant by skewing the upright design, which is
    /// closer to what the author asked for than upright text. That is reported
    /// too, because a synthesized slant is not the family's own drawing.
    pub fn select_style(&mut self, family: Option<&str>, requested: FontStyle) -> FontStyle {
        let fallback;
        let family = match family {
            Some(name) => name,
            None => {
                fallback = self.fallback_family_name();
                fallback.as_str()
            }
        };

        let offered = self.offered_styles(family);
        if offered.has(requested) || offered.is_empty() {
            return requested;
        }

        let substitute = font_style_substitutes(requested)
            .into_iter()
            .find(|style| offered.has(*style))
            .expect("a family with faces offers a slant other than the one it is missing");

        if font_style_is_slanted(requested) && substitute == FontStyle::Normal {
            // The family ships nothing but upright faces, and skewing one is
            // closer to the request than setting the text upright. Handing the
            // request through unchanged is what asks the shaper for that.
            self.report_missing_style(family, requested, requested, true);
            return requested;
        }
        self.report_missing_style(family, requested, substitute, false);
        substitute
    }

    /// The family a text that names none of its own is set in, which is the
    /// database's own sans-serif.
    fn fallback_family_name(&self) -> String {
        self.inner.db().family_name(&cosmic_text::Family::SansSerif).to_owned()
    }

    /// The slants the faces registered under `family` are drawn in.
    fn offered_styles(&self, family: &str) -> FaceStyles {
        let key = family_match_key(family);
        let mut styles = FaceStyles::default();
        for face in self.inner.db().faces() {
            if face.families.iter().any(|(name, _)| family_match_key(name) == key) {
                styles.insert(font_style_of_face(face.style));
            }
        }
        styles
    }

    fn report_missing_style(&mut self, family: &str, requested: FontStyle, used: FontStyle, synthesized: bool) {
        if self.pending_fonts {
            return;
        }
        let key = (family.to_owned(), requested);
        if self.reported_missing_styles.contains(&key)
            || self.reported_missing_styles.len() >= MAX_MISSING_STYLE_DIAGNOSTICS
        {
            return;
        }
        if self.reported_missing_styles.insert(key) {
            if synthesized {
                tracing::warn!(
                    family,
                    ?requested,
                    "no face in this family is slanted; synthesizing the slant from the \
                     upright design"
                );
            } else {
                tracing::warn!(
                    family,
                    ?requested,
                    ?used,
                    "no face in this family is drawn in the requested style; setting the \
                     text in the nearest one it ships"
                );
            }
        }
    }

    /// Number of font faces currently registered in the database. Zero when the
    /// `embedded-font` feature is off and no game font has been registered yet.
    pub fn face_count(&self) -> usize {
        self.inner.db().faces().count()
    }

    pub(crate) fn report_missing_glyph(&mut self, font_id: cosmic_text::fontdb::ID, cluster: &str) {
        if self.pending_fonts {
            return;
        }
        let key = (font_id, cluster.to_owned());
        if self.reported_missing_glyphs.contains(&key)
            || self.reported_missing_glyphs.len() >= MAX_MISSING_GLYPH_DIAGNOSTICS
        {
            return;
        }
        if self.reported_missing_glyphs.insert(key) {
            let codepoints = cluster
                .chars()
                .map(|character| format!("U+{:04X}", character as u32))
                .collect::<Vec<_>>()
                .join(" ");
            tracing::warn!(
                ?font_id,
                codepoints,
                "font fallback exhausted; rendering the font's missing-glyph symbol"
            );
        }
    }

    #[cfg(all(test, feature = "embedded-font"))]
    pub(crate) fn reported_missing_glyph_count(&self) -> usize {
        self.reported_missing_glyphs.len()
    }

    #[cfg(all(test, feature = "embedded-font"))]
    pub(crate) fn reported_missing_style_count(&self) -> usize {
        self.reported_missing_styles.len()
    }
}

/// The fonts a CSS family list asks for, in the order it asks for them, each
/// as the family the database knows it by: a face registered under an
/// `@font-face` alias, a family the database holds, or the family a generic
/// name stands for. Names nothing answers are left out.
pub(crate) fn family_chain(
    db: &cosmic_text::fontdb::Database,
    custom_faces: &HashMap<String, Vec<RegisteredFontFace>>,
    css_family: &str,
    weight: u16,
    style: FontStyle,
) -> Vec<FamilyCandidate> {
    let mut chain = Vec::new();
    for requested in css_family.split(',').map(normalize_family_name) {
        if requested.is_empty() {
            continue;
        }
        let candidate = match_custom_face(custom_faces, requested, weight, style)
            .or_else(|| match_family_name(db, requested).map(|family| FamilyCandidate { family, face_ids: None }))
            .or_else(|| resolve_generic_family(db, requested).map(|family| FamilyCandidate { family, face_ids: None }));
        if let Some(candidate) = candidate
            && !chain.contains(&candidate)
        {
            chain.push(candidate);
        }
    }
    chain
}

fn match_custom_face(
    custom_faces: &HashMap<String, Vec<RegisteredFontFace>>,
    requested: &str,
    weight: u16,
    style: FontStyle,
) -> Option<FamilyCandidate> {
    let entries = custom_faces.get(&family_match_key(requested))?;
    let best = entries.iter().min_by_key(|entry| {
        let style_penalty = if entry.style == style {
            0u8
        } else if font_style_is_slanted(style) && font_style_is_slanted(entry.style) {
            1u8
        } else {
            2u8
        };
        (style_penalty, entry.weight.abs_diff(weight))
    })?;
    Some(FamilyCandidate {
        family: best.actual_family.clone(),
        face_ids: Some(best.ids.clone()),
    })
}

fn resolve_generic_family(db: &cosmic_text::fontdb::Database, requested: &str) -> Option<String> {
    let generic = match family_match_key(requested).as_str() {
        "serif" | "uiserif" => cosmic_text::Family::Serif,
        "monospace" | "uimonospace" => cosmic_text::Family::Monospace,
        "cursive" => cosmic_text::Family::Cursive,
        "fantasy" => cosmic_text::Family::Fantasy,
        "sansserif" | "systemui" | "applesystem" | "blinkmacsystemfont" | "uisansserif" => {
            cosmic_text::Family::SansSerif
        }
        _ => return None,
    };
    let name = db.family_name(&generic);
    match_family_name(db, name).or_else(|| match_family_name(db, db.family_name(&cosmic_text::Family::SansSerif)))
}

fn match_family_name(db: &cosmic_text::fontdb::Database, requested: &str) -> Option<String> {
    let requested_key = family_match_key(requested);
    db.faces()
        .flat_map(|face| face.families.iter().map(|(name, _)| name))
        .find(|name| family_match_key(name) == requested_key)
        .cloned()
}

impl Default for FontSystem {
    fn default() -> Self {
        Self::new()
    }
}

fn normalize_family_name(value: &str) -> &str {
    value.trim().trim_matches('"').trim_matches('\'').trim()
}

fn family_match_key(value: &str) -> String {
    value
        .chars()
        .filter(|ch| !ch.is_whitespace() && *ch != '-' && *ch != '_')
        .flat_map(char::to_lowercase)
        .collect()
}

#[cfg(test)]
#[path = "tests/font_system/mod.rs"]
mod tests;
