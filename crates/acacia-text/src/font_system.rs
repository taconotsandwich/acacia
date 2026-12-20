use crate::FontStyle;
use acacia_ecs::Resource;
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

/// Whether `style` is a slant, which a shaper can synthesize from an upright
/// face when no face is drawn in it.
fn font_style_is_slanted(style: FontStyle) -> bool {
    matches!(style, FontStyle::Italic | FontStyle::Oblique)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FamilyCandidate {
    pub(crate) family: String,
    pub(crate) face_ids: Option<Vec<cosmic_text::fontdb::ID>>,
}

pub(crate) type CustomFaceMap = HashMap<cosmic_text::fontdb::ID, (String, cosmic_text::fontdb::ID)>;

pub struct FontSystem {
    inner: cosmic_text::FontSystem,
    pending_fonts: bool,
    /// Secondary `fontdb::Database` indexing `@font-face` aliases with their
    /// authored weight and style descriptors, sharing font bytes with `inner`.
    custom_db: cosmic_text::fontdb::Database,
    custom_faces: CustomFaceMap,
    reported_missing_glyphs: HashSet<(cosmic_text::fontdb::ID, String)>,
    reported_missing_styles: HashSet<(String, FontStyle)>,
    /// The last snapshot [`FontSystem::metrics_source`] took, handed out
    /// again until the faces change.
    metrics_source: std::sync::Mutex<Option<FontMetricsSource>>,
    revision: u64,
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
            custom_db: cosmic_text::fontdb::Database::new(),
            custom_faces: HashMap::new(),
            reported_missing_glyphs: HashSet::new(),
            reported_missing_styles: HashSet::new(),
            metrics_source: std::sync::Mutex::new(None),
            revision: 0,
        }
    }

    /// Monotonically incremented whenever fonts are registered or pending font
    /// loads settle.
    pub fn revision(&self) -> u64 {
        self.revision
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
        if settled {
            self.revision = self.revision.wrapping_add(1);
        }
        settled
    }

    pub fn register_font_data(&mut self, data: Vec<u8>) -> bool {
        let before = self.face_count();
        self.inner.db_mut().load_font_data(data);
        let added = self.face_count() > before;
        if added {
            self.reported_missing_glyphs.clear();
            self.reported_missing_styles.clear();
            self.revision = self.revision.wrapping_add(1);
        }
        added
    }

    /// Registers font data under an authored `@font-face` family alias and descriptor.
    pub fn register_font_face(&mut self, family: &str, weight: u16, style: FontStyle, data: Vec<u8>) -> bool {
        let alias = normalize_family_name(family);
        if alias.is_empty() || data.is_empty() {
            return false;
        }
        let source = cosmic_text::fontdb::Source::Binary(std::sync::Arc::new(data));
        let new_ids = self.inner.db_mut().load_font_source(source);
        if new_ids.is_empty() {
            return false;
        }
        let mut added = false;
        for id in new_ids {
            let Some(face) = self.inner.db().face(id) else {
                continue;
            };
            let Some(actual_family) = face.families.first().map(|(name, _)| name.clone()) else {
                continue;
            };
            let mut alias_info = face.clone();
            alias_info.id = cosmic_text::fontdb::ID::dummy();
            alias_info.families = vec![(alias.to_owned(), cosmic_text::fontdb::Language::English_UnitedStates)];
            alias_info.weight = cosmic_text::Weight(weight);
            alias_info.style = font_style_attribute(style);
            let alias_id = self.custom_db.push_face_info(alias_info);
            self.custom_faces.insert(alias_id, (actual_family, id));
            added = true;
        }
        if !added {
            return false;
        }
        self.reported_missing_glyphs.clear();
        self.reported_missing_styles.clear();
        self.revision = self.revision.wrapping_add(1);
        true
    }

    pub fn resolve_family_name(&self, css_family: &str) -> Option<String> {
        self.resolve_family_chain(css_family, 400, FontStyle::Normal)
            .into_iter()
            .next()
            .map(|candidate| candidate.family)
    }

    pub(crate) fn resolve_family_chain(&self, css_family: &str, weight: u16, style: FontStyle) -> Vec<FamilyCandidate> {
        family_chain(
            self.inner.db(),
            &self.custom_db,
            &self.custom_faces,
            css_family,
            weight,
            style,
        )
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
        let source = FontMetricsSource::new(
            self.inner.db().clone(),
            self.custom_db.clone(),
            self.custom_faces.clone(),
        );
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

        let Some(id) = query_family_name(self.inner.db(), family, 400, requested) else {
            return requested;
        };
        let matched = self
            .inner
            .db()
            .face(id)
            .map_or(requested, |face| font_style_of_face(face.style));
        if matched == requested {
            return requested;
        }

        if font_style_is_slanted(requested) && matched == FontStyle::Normal {
            // The family ships nothing but upright faces, and skewing one is
            // closer to the request than setting the text upright. Handing the
            // request through unchanged is what asks the shaper for that.
            self.report_missing_style(family, requested, requested, true);
            return requested;
        }
        self.report_missing_style(family, requested, matched, false);
        matched
    }

    /// The family a text that names none of its own is set in, which is the
    /// database's own sans-serif.
    fn fallback_family_name(&self) -> String {
        self.inner.db().family_name(&cosmic_text::Family::SansSerif).to_owned()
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
    custom_db: &cosmic_text::fontdb::Database,
    custom_faces: &CustomFaceMap,
    css_family: &str,
    weight: u16,
    style: FontStyle,
) -> Vec<FamilyCandidate> {
    let mut chain = Vec::new();
    for requested in css_family.split(',').map(normalize_family_name) {
        if requested.is_empty() {
            continue;
        }
        let candidate = query_family_name(custom_db, requested, weight, style)
            .and_then(|alias_id| custom_faces.get(&alias_id))
            .map(|(actual_family, inner_id)| FamilyCandidate {
                family: actual_family.clone(),
                face_ids: Some(vec![*inner_id]),
            })
            .or_else(|| resolve_database_family(db, requested, weight, style));
        if let Some(candidate) = candidate
            && !chain.contains(&candidate)
        {
            chain.push(candidate);
        }
    }
    chain
}

fn resolve_database_family(
    db: &cosmic_text::fontdb::Database,
    requested: &str,
    weight: u16,
    style: FontStyle,
) -> Option<FamilyCandidate> {
    if let Some(id) = query_family_name(db, requested, weight, style) {
        let family = matched_family_name(db.face(id)?, requested)?;
        return Some(FamilyCandidate { family, face_ids: None });
    }
    let generic = generic_family(requested)?;
    let id = db.query(&cosmic_text::fontdb::Query {
        families: &[generic, cosmic_text::Family::SansSerif],
        weight: cosmic_text::Weight(weight),
        stretch: cosmic_text::Stretch::Normal,
        style: font_style_attribute(style),
    })?;
    let face = db.face(id)?;
    let family = matched_family_name(face, db.family_name(&generic))
        .or_else(|| matched_family_name(face, db.family_name(&cosmic_text::Family::SansSerif)))?;
    Some(FamilyCandidate { family, face_ids: None })
}

fn query_family_name(
    db: &cosmic_text::fontdb::Database,
    requested: &str,
    weight: u16,
    style: FontStyle,
) -> Option<cosmic_text::fontdb::ID> {
    let query = |name| {
        db.query(&cosmic_text::fontdb::Query {
            families: &[cosmic_text::Family::Name(name)],
            weight: cosmic_text::Weight(weight),
            stretch: cosmic_text::Stretch::Normal,
            style: font_style_attribute(style),
        })
    };
    if let Some(id) = query(requested) {
        return Some(id);
    }
    let requested_key = family_match_key(requested);
    let canonical = db
        .faces()
        .flat_map(|face| face.families.iter().map(|(name, _)| name.as_str()))
        .find(|name| family_match_key(name) == requested_key)?;
    query(canonical)
}

fn generic_family(requested: &str) -> Option<cosmic_text::Family<'static>> {
    match family_match_key(requested).as_str() {
        "serif" | "uiserif" => Some(cosmic_text::Family::Serif),
        "monospace" | "uimonospace" => Some(cosmic_text::Family::Monospace),
        "cursive" => Some(cosmic_text::Family::Cursive),
        "fantasy" => Some(cosmic_text::Family::Fantasy),
        "sansserif" | "systemui" | "applesystem" | "blinkmacsystemfont" | "uisansserif" => {
            Some(cosmic_text::Family::SansSerif)
        }
        _ => None,
    }
}

fn matched_family_name(face: &cosmic_text::fontdb::FaceInfo, preferred: &str) -> Option<String> {
    let key = family_match_key(preferred);
    face.families
        .iter()
        .find(|(name, _)| name == preferred || family_match_key(name) == key)
        .or_else(|| face.families.first())
        .map(|(name, _)| name.clone())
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
