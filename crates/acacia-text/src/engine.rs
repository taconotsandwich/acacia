//! Engine-facing font helpers and state accessors that sit outside the game
//! script API.

use acacia_loader::AssetError;

use crate::font_asset::Font;
use crate::font_system::font_style_of_face;
use crate::shaper::TextAttributes;
use crate::style::FontStyle;

/// Engine-only backing data for a loaded [`Font`].
#[derive(Clone, Debug)]
pub struct FontState {
    pub bytes: Vec<u8>,
    pub family: String,
    pub weight: u16,
    pub style: FontStyle,
    pub stretch: cosmic_text::Stretch,
}

impl FontState {
    pub fn of(font: &Font) -> &Self {
        &font.state
    }

    pub fn of_mut(font: &mut Font) -> &mut Self {
        &mut font.state
    }
}

/// Construct a [`Font`] directly from pre-parsed engine state.
pub fn font_from_state(state: FontState) -> Font {
    Font { state }
}

/// Validate and construct a [`Font`] from OpenType/TrueType bytes.
pub fn font_from_bytes(bytes: &[u8]) -> Result<Font, AssetError> {
    let mut database = cosmic_text::fontdb::Database::new();
    database.load_font_data(bytes.to_vec());
    let face = database
        .faces()
        .next()
        .filter(|face| !face.families.is_empty())
        .ok_or_else(|| AssetError::Deserialize("font contains no usable OpenType or TrueType face".into()))?;
    Ok(Font {
        state: FontState {
            bytes: bytes.to_vec(),
            family: face.families[0].0.clone(),
            weight: face.weight.0,
            style: font_style_of_face(face.style),
            stretch: face.stretch,
        },
    })
}

/// Build shaper [`TextAttributes`] referencing `font`'s family, weight, style and stretch.
pub fn font_text_attributes(font: &Font) -> TextAttributes<'_> {
    TextAttributes {
        family: Some(&font.state.family),
        weight: Some(font.state.weight),
        style: font.state.style,
        stretch: font.state.stretch,
        ..Default::default()
    }
}
