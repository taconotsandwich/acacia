use acacia_ecs::Resource;

const JETBRAINS_MONO: &[u8] = include_bytes!("../fonts/JetBrainsMono-Regular.ttf");

pub struct FontSystem {
    inner: cosmic_text::FontSystem,
}

impl Resource for FontSystem {}

impl FontSystem {
    pub fn new() -> Self {
        let mut db = cosmic_text::fontdb::Database::new();
        db.load_font_data(JETBRAINS_MONO.to_vec());
        db.set_monospace_family("JetBrains Mono");
        db.set_sans_serif_family("JetBrains Mono");
        db.set_serif_family("JetBrains Mono");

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
}

impl Default for FontSystem {
    fn default() -> Self {
        Self::new()
    }
}
