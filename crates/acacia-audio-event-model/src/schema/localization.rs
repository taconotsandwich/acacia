use acacia_audio_core::engine::AssetReferences;
use acacia_audio_core::engine::Validate;
use acacia_binary::Value;
use acacia_core::{Asset, Resource};
use serde::{Deserialize, Serialize};

use acacia_audio_core::AudioError;
use acacia_audio_core::{validation::invalid, validation::non_empty};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioLanguageVariant {
    pub language: String,
    pub reference: String,
}

/// What a language document authors: the asset it resolves to in each language,
/// falling back to `reference`. `AudioLanguageVariants` is the loaded asset
/// around it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioLanguageVariantsDefinition {
    pub reference: String,
    #[serde(default)]
    pub variants: Vec<AudioLanguageVariant>,
}

/// What one asset resolves to in each language. Scripts load it; its content is
/// made in the editor.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioLanguageVariants {
    pub(crate) definition: AudioLanguageVariantsDefinition,
}

impl From<AudioLanguageVariantsDefinition> for AudioLanguageVariants {
    fn from(definition: AudioLanguageVariantsDefinition) -> Self {
        Self { definition }
    }
}

impl Resource for AudioLanguageVariants {}

impl Asset for AudioLanguageVariants {
    const TYPE_NAME: &'static str = "acacia.audio.audiolanguagevariants";
}

impl AudioLanguageVariantsDefinition {
    /// Build a document from its decoded `.acaciadata` value.
    pub fn from_value(value: Value) -> Result<Self, AudioError> {
        let document: Self = acacia_binary::from_value(value).map_err(|error| invalid(error.to_string()))?;
        document.validate()?;
        Ok(document)
    }

    /// The asset this document means in `language`.
    pub fn reference_for(&self, language: Option<&str>) -> &str {
        language
            .and_then(|language| self.variants.iter().find(|variant| variant.language == language))
            .map_or(&self.reference, |variant| &variant.reference)
    }
}

impl AssetReferences for AudioLanguageVariantsDefinition {
    fn asset_references(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.reference.as_str()).chain(self.variants.iter().map(|variant| variant.reference.as_str()))
    }

    fn asset_references_mut(&mut self) -> Vec<&mut String> {
        std::iter::once(&mut self.reference)
            .chain(self.variants.iter_mut().map(|variant| &mut variant.reference))
            .collect()
    }
}

impl Validate for AudioLanguageVariantsDefinition {
    fn validate(&self) -> Result<(), AudioError> {
        non_empty("reference", &self.reference)?;
        for (index, variant) in self.variants.iter().enumerate() {
            non_empty(&format!("variants[{index}].language"), &variant.language)?;
            non_empty(&format!("variants[{index}].reference"), &variant.reference)?;
            if self.variants[..index]
                .iter()
                .any(|other| other.language == variant.language)
            {
                return Err(invalid(format!(
                    "variants[{index}].language: duplicate language '{}'",
                    variant.language
                )));
            }
        }
        Ok(())
    }
}
