use acacia_core::{Asset, Resource};
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use acacia_ui_style::FontStyle;

use crate::TextAttributes;
use crate::font_system::font_style_of_face;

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
            .ok_or_else(|| AssetError::Deserialize("font contains no usable OpenType or TrueType face".into()))?;
        Ok(Self {
            bytes: bytes.to_vec(),
            family: face.families[0].0.clone(),
            weight: face.weight.0,
            style: font_style_of_face(face.style),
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
#[path = "tests/font_asset/mod.rs"]
mod tests;
