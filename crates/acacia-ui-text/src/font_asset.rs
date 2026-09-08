use acacia_core::{Asset, Resource};
use acacia_loader::{AssetError, AssetLoader, LoadContext};

/// One validated OpenType or TrueType font, shared by UI and world text.
#[derive(Clone, Debug)]
pub struct Font {
    pub bytes: Vec<u8>,
    pub family: String,
}

impl Resource for Font {}
impl Asset for Font {
    const TYPE_NAME: &'static str = "acacia.uitext.font";
}

impl Font {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, AssetError> {
        let mut database = cosmic_text::fontdb::Database::new();
        database.load_font_data(bytes.to_vec());
        let family = database
            .faces()
            .next()
            .and_then(|face| face.families.first())
            .map(|(family, _)| family.clone())
            .ok_or_else(|| {
                AssetError::Deserialize("font contains no usable OpenType or TrueType face".into())
            })?;
        Ok(Self {
            bytes: bytes.to_vec(),
            family,
        })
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
}
