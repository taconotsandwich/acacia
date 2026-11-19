//! The binary loaders of the typed audio documents.

use acacia_binary::binary_value;
use acacia_loader::{AssetError, AssetLoader, LoadContext};

use super::{
    AudioConversionProfile, AudioLanguageVariants, AudioReflectSettings, AudioStateGroup,
    AudioSurfaceMaterial, MidiSamplerDocument,
};

macro_rules! document_loader {
    ($loader:ident, $asset:ty) => {
        pub struct $loader;

        impl AssetLoader for $loader {
            type Asset = $asset;

            fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<$asset, AssetError> {
                <$asset>::from_value(binary_value::decode(bytes)?)
                    .map_err(|error| AssetError::Deserialize(error.to_string()))
            }

            fn extensions(&self) -> &[&str] {
                &["acaciadata"]
            }
        }
    };
}

document_loader!(AudioStateGroupLoader, AudioStateGroup);
document_loader!(AudioSurfaceMaterialLoader, AudioSurfaceMaterial);
document_loader!(AudioConversionProfileLoader, AudioConversionProfile);
document_loader!(AudioLanguageVariantsLoader, AudioLanguageVariants);
document_loader!(AudioReflectSettingsLoader, AudioReflectSettings);
document_loader!(MidiSamplerDocumentLoader, MidiSamplerDocument);

#[cfg(test)]
#[path = "../tests/event/schema/loaders.rs"]
mod tests;
