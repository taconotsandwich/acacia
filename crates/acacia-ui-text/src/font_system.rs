use acacia_ecs::Resource;

#[cfg(feature = "embedded-font")]
const JETBRAINS_MONO: &[u8] = include_bytes!("../fonts/JetBrainsMono-Regular.ttf");

pub struct FontSystem {
    inner: cosmic_text::FontSystem,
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
        self.face_count() > before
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
mod tests {
    use super::*;

    #[cfg(feature = "embedded-font")]
    #[test]
    fn resolves_font_family_case_and_separator_variants() {
        let fs = FontSystem::new();

        assert_eq!(
            fs.resolve_family_name("\"jetbrains mono\", monospace")
                .as_deref(),
            Some("JetBrains Mono")
        );
        assert_eq!(
            fs.resolve_family_name("jetbrains_mono").as_deref(),
            Some("JetBrains Mono")
        );
    }

    #[cfg(feature = "embedded-font")]
    #[test]
    fn register_font_data_reports_new_faces() {
        let mut fs = FontSystem::new();

        assert!(!fs.register_font_data(Vec::new()));
        assert!(fs.register_font_data(JETBRAINS_MONO.to_vec()));
    }

    #[cfg(feature = "embedded-font")]
    #[test]
    fn embedded_font_populates_database() {
        assert!(FontSystem::new().face_count() > 0);
    }

    #[cfg(not(feature = "embedded-font"))]
    #[test]
    fn database_starts_empty_without_embedded_font() {
        let fs = FontSystem::new();

        assert_eq!(fs.face_count(), 0);
        assert_eq!(fs.resolve_family_name("jetbrains mono"), None);
        // The registration API is unchanged; empty data still registers nothing.
        assert!(!FontSystem::new().register_font_data(Vec::new()));
    }
}
