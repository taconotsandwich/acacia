use acacia_core::{Asset, Resource};
use acacia_loader::{AssetError, AssetLoader, LoadContext};

use crate::engine::{FontState, font_from_bytes};

/// One validated OpenType or TrueType font, shared by UI and world text.
#[derive(Clone, Debug)]
pub struct Font {
    pub(crate) state: FontState,
}

impl Resource for Font {}
impl Asset for Font {
    const TYPE_NAME: &'static str = "acacia.text.font";
}

impl Font {
    /// Family name reported by the font face.
    pub fn family(&self) -> &str {
        &self.state.family
    }

    /// Numeric CSS/OpenType weight of the font face (e.g. 400 for regular).
    pub fn weight(&self) -> u16 {
        self.state.weight
    }
}

pub struct FontLoader;
impl AssetLoader for FontLoader {
    type Asset = Font;

    fn load(&self, bytes: &[u8], _context: &mut LoadContext) -> Result<Font, AssetError> {
        font_from_bytes(bytes)
    }

    fn extensions(&self) -> &[&str] {
        &["ttf", "otf"]
    }
}

#[cfg(test)]
#[path = "tests/font_asset/mod.rs"]
mod tests;
