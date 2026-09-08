use acacia_ecs::Resource;
use hashbrown::HashSet;

#[cfg(feature = "embedded-font")]
const JETBRAINS_MONO: &[u8] = include_bytes!("../fonts/JetBrainsMono-Regular.ttf");
const MAX_MISSING_GLYPH_DIAGNOSTICS: usize = 128;
const MAX_MISSING_STYLE_DIAGNOSTICS: usize = 64;

/// The slant of the face a text is set in.
///
/// This is the shaper's vocabulary for CSS `font-style`. It names a face to
/// select, not an effect to apply: `Italic` asks for the family's italic
/// design, and only a family that ships no slanted face at all has one
/// synthesized from its upright design instead.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FontStyle {
    /// The upright face.
    #[default]
    Normal,
    /// The italic face, which is a separate design rather than a slant.
    Italic,
    /// The oblique face, which is the upright design slanted.
    Oblique,
}

impl FontStyle {
    /// The Cosmic Text shaping attribute this slant asks for.
    pub(crate) fn attribute(self) -> cosmic_text::Style {
        match self {
            FontStyle::Normal => cosmic_text::Style::Normal,
            FontStyle::Italic => cosmic_text::Style::Italic,
            FontStyle::Oblique => cosmic_text::Style::Oblique,
        }
    }

    /// The slant a registered face is drawn in.
    pub(crate) fn of_face(style: cosmic_text::Style) -> Self {
        match style {
            cosmic_text::Style::Normal => FontStyle::Normal,
            cosmic_text::Style::Italic => FontStyle::Italic,
            cosmic_text::Style::Oblique => FontStyle::Oblique,
        }
    }

    /// The slants this request is set in instead when no face is drawn in it,
    /// best first.
    ///
    /// CSS font matching treats italic and oblique as each other's nearest
    /// neighbour, so either slant is answered by the other before it falls back
    /// to upright. An upright request has no near neighbour and takes whichever
    /// slanted face the family ships, oblique first because it is the upright
    /// design rather than a different one.
    fn substitutes(self) -> [FontStyle; 2] {
        match self {
            FontStyle::Normal => [FontStyle::Oblique, FontStyle::Italic],
            FontStyle::Italic => [FontStyle::Oblique, FontStyle::Normal],
            FontStyle::Oblique => [FontStyle::Italic, FontStyle::Normal],
        }
    }

    /// Whether this is a slant, which a shaper can synthesize from an upright
    /// face when no face is drawn in it.
    fn is_slanted(self) -> bool {
        matches!(self, FontStyle::Italic | FontStyle::Oblique)
    }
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

pub struct FontSystem {
    inner: cosmic_text::FontSystem,
    pending_fonts: bool,
    reported_missing_glyphs: HashSet<(cosmic_text::fontdb::ID, String)>,
    reported_missing_styles: HashSet<(String, FontStyle)>,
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
        }

        let locale = String::from("en-US");
        Self {
            inner: cosmic_text::FontSystem::new_with_locale_and_db(locale, db),
            pending_fonts: false,
            reported_missing_glyphs: HashSet::new(),
            reported_missing_styles: HashSet::new(),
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

    pub fn resolve_family_name(&self, css_family: &str) -> Option<String> {
        for requested in css_family.split(',').map(normalize_family_name) {
            if requested.is_empty() || is_generic_family(requested) {
                continue;
            }

            if let Some(name) = self.match_family_name(requested) {
                return Some(name);
            }
        }

        None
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

        let substitute = requested
            .substitutes()
            .into_iter()
            .find(|style| offered.has(*style))
            .expect("a family with faces offers a slant other than the one it is missing");

        if requested.is_slanted() && substitute == FontStyle::Normal {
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
        self.inner
            .db()
            .family_name(&cosmic_text::Family::SansSerif)
            .to_owned()
    }

    /// The slants the faces registered under `family` are drawn in.
    fn offered_styles(&self, family: &str) -> FaceStyles {
        let key = family_match_key(family);
        let mut styles = FaceStyles::default();
        for face in self.inner.db().faces() {
            if face
                .families
                .iter()
                .any(|(name, _)| family_match_key(name) == key)
            {
                styles.insert(FontStyle::of_face(face.style));
            }
        }
        styles
    }

    fn report_missing_style(
        &mut self,
        family: &str,
        requested: FontStyle,
        used: FontStyle,
        synthesized: bool,
    ) {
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

    fn match_family_name(&self, requested: &str) -> Option<String> {
        let requested_key = family_match_key(requested);
        self.inner
            .db()
            .faces()
            .flat_map(|face| face.families.iter().map(|(name, _)| name))
            .find(|name| family_match_key(name) == requested_key)
            .cloned()
    }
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

fn is_generic_family(value: &str) -> bool {
    matches!(
        family_match_key(value).as_str(),
        "serif" | "sansserif" | "monospace" | "cursive" | "fantasy"
    )
}

#[cfg(test)]
#[path = "tests/font_system/mod.rs"]
mod tests;
