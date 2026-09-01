use acacia_ecs::Resource;
use hashbrown::HashSet;

#[cfg(feature = "embedded-font")]
const JETBRAINS_MONO: &[u8] = include_bytes!("../fonts/JetBrainsMono-Regular.ttf");
const MAX_MISSING_GLYPH_DIAGNOSTICS: usize = 128;

pub struct FontSystem {
    inner: cosmic_text::FontSystem,
    reported_missing_glyphs: HashSet<(cosmic_text::fontdb::ID, String)>,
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
            reported_missing_glyphs: HashSet::new(),
        }
    }

    pub fn inner(&self) -> &cosmic_text::FontSystem {
        &self.inner
    }

    pub fn inner_mut(&mut self) -> &mut cosmic_text::FontSystem {
        &mut self.inner
    }

    pub fn register_font_data(&mut self, data: Vec<u8>) -> bool {
        let before = self.face_count();
        self.inner.db_mut().load_font_data(data);
        let added = self.face_count() > before;
        if added {
            self.reported_missing_glyphs.clear();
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

    /// Number of font faces currently registered in the database. Zero when the
    /// `embedded-font` feature is off and no game font has been registered yet.
    pub fn face_count(&self) -> usize {
        self.inner.db().faces().count()
    }

    pub(crate) fn report_missing_glyph(&mut self, font_id: cosmic_text::fontdb::ID, cluster: &str) {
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
