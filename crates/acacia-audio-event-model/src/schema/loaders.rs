//! The binary loaders of the typed audio documents.

use acacia_binary::binary_value;
use acacia_loader::{AssetError, AssetLoader, LoadContext};

use super::{
    AudioConversionProfile, AudioLanguageVariants, AudioLanguageVariantsDefinition, AudioStateGroup,
    MidiSamplerDocument,
};
use acacia_audio_core::AudioError;
use acacia_audio_spatial::engine::reflect_settings_from_value;
use acacia_audio_spatial::schema::{AudioReflectSettings, AudioSurfaceMaterial, AudioSurfaceMaterialDefinition};

macro_rules! document_loader {
    ($loader:ident, $asset:ty, $decode:expr) => {
        pub struct $loader;

        impl AssetLoader for $loader {
            type Asset = $asset;

            fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<$asset, AssetError> {
                let value = binary_value::decode(bytes).map_err(acacia_loader::engine::asset_error_from_binary)?;
                let decode = $decode;
                decode(value).map_err(|error: AudioError| AssetError::Deserialize(error.to_string()))
            }

            fn extensions(&self) -> &[&str] {
                &["acaciadata"]
            }
        }
    };
}

document_loader!(AudioStateGroupLoader, AudioStateGroup, AudioStateGroup::from_value);
document_loader!(AudioSurfaceMaterialLoader, AudioSurfaceMaterial, |value| {
    AudioSurfaceMaterialDefinition::from_value(value).map(AudioSurfaceMaterial::from)
});
document_loader!(
    AudioConversionProfileLoader,
    AudioConversionProfile,
    AudioConversionProfile::from_value
);
document_loader!(AudioLanguageVariantsLoader, AudioLanguageVariants, |value| {
    AudioLanguageVariantsDefinition::from_value(value).map(AudioLanguageVariants::from)
});
document_loader!(
    AudioReflectSettingsLoader,
    AudioReflectSettings,
    reflect_settings_from_value
);
document_loader!(
    MidiSamplerDocumentLoader,
    MidiSamplerDocument,
    MidiSamplerDocument::from_value
);
