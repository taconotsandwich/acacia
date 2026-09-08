use acacia_core::{Asset, Resource};
use acacia_loader::{AssetError, AssetLoader, LoadContext};

use crate::{FontStyle, TextAttributes};

/// One validated OpenType or TrueType font, shared by UI and world text.
#[derive(Clone, Debug)]
pub struct Font {
    pub bytes: Vec<u8>,
    pub family: String,
    pub weight: u16,
    pub style: FontStyle,
    pub stretch: cosmic_text::Stretch,
}

impl Resource for Font {}
impl Asset for Font {
    const TYPE_NAME: &'static str = "acacia.uitext.font";
}

impl Font {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, AssetError> {
        let mut database = cosmic_text::fontdb::Database::new();
        database.load_font_data(bytes.to_vec());
        let face = database
            .faces()
            .next()
            .filter(|face| !face.families.is_empty())
            .ok_or_else(|| {
                AssetError::Deserialize("font contains no usable OpenType or TrueType face".into())
            })?;
        Ok(Self {
            bytes: bytes.to_vec(),
            family: face.families[0].0.clone(),
            weight: face.weight.0,
            style: FontStyle::of_face(face.style),
            stretch: face.stretch,
        })
    }

    pub fn text_attributes(&self) -> TextAttributes<'_> {
        TextAttributes {
            family: Some(&self.family),
            weight: Some(self.weight),
            style: self.style,
            stretch: self.stretch,
            ..Default::default()
        }
    }
}

pub struct FontLoader;
impl AssetLoader for FontLoader {
    type Asset = Font;

    fn load(&self, bytes: &[u8], _context: &mut LoadContext) -> Result<Font, AssetError> {
        Font::from_bytes(bytes)
    }

    fn extensions(&self) -> &[&str] {
        &["ttf", "otf"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_rejects_invalid_bytes() {
        assert!(Font::from_bytes(b"not a font").is_err());
    }

    #[test]
    fn font_preserves_bytes_and_family_used_by_the_shared_shaper() {
        let bytes = include_bytes!("../fonts/JetBrainsMono-Regular.ttf");
        let font = Font::from_bytes(bytes).unwrap();
        assert_eq!(font.bytes, bytes);
        let mut system = crate::FontSystem::new();
        system.register_font_data(font.bytes);
        assert!(system.resolve_family_name(&font.family).is_some());
    }

    #[test]
    fn typed_fonts_select_their_real_faces_within_one_family() {
        let fonts = [
            Font::from_bytes(include_bytes!(
                "tests/fixtures/font-face/NotoSerif-Regular.ttf"
            ))
            .unwrap(),
            Font::from_bytes(include_bytes!(
                "tests/fixtures/font-face/NotoSerif-BoldItalic.ttf"
            ))
            .unwrap(),
        ];
        assert_eq!(fonts[0].family, fonts[1].family);
        assert_eq!((fonts[0].weight, fonts[0].style), (400, FontStyle::Normal));
        assert_eq!((fonts[1].weight, fonts[1].style), (700, FontStyle::Italic));
        let mut system = crate::FontSystem::new();
        for font in &fonts {
            system.register_font_data(font.bytes.clone());
        }
        let mut selected_faces = Vec::new();
        for font in &fonts {
            let mut shaper = crate::TextShaper::new(&mut system, 24.0, 28.0);
            let shaped = shaper.shape(
                &mut system,
                &crate::PreparedText::verbatim("Ag"),
                font.text_attributes(),
                f32::INFINITY,
            );
            assert_eq!(shaped.lines[0].glyphs.len(), 2);
            let mut selected = None;
            for glyph in &shaped.lines[0].glyphs {
                let face = system.inner_mut().db().face(glyph.font_id).unwrap();
                assert_eq!(face.families[0].0, font.family);
                assert_eq!(face.weight.0, font.weight);
                assert_eq!(FontStyle::of_face(face.style), font.style);
                assert_eq!(face.stretch, font.stretch);
                assert!(!glyph
                    .cache_key_flags
                    .contains(cosmic_text::CacheKeyFlags::FAKE_ITALIC));
                selected = Some(face.id);
            }
            selected_faces.push(selected.unwrap());
        }
        assert_ne!(selected_faces[0], selected_faces[1]);
    }
}
