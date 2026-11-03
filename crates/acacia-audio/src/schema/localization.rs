use serde::{Deserialize, Serialize};

use super::{invalid, non_empty};
use crate::AudioError;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioLanguageVariant {
    pub language: String,
    pub reference: String,
}

/// What one asset resolves to in each language, falling back to `reference`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioLanguageVariants {
    pub reference: String,
    #[serde(default)]
    pub variants: Vec<AudioLanguageVariant>,
}

impl AudioLanguageVariants {
    /// Fails while the runtime cannot select by language.
    pub fn require_runtime_support() -> Result<(), AudioError> {
        crate::event::gate::delivery::language_variants()
    }

    pub fn asset_references(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.reference.as_str()).chain(
            self.variants
                .iter()
                .map(|variant| variant.reference.as_str()),
        )
    }

    pub fn asset_references_mut(&mut self) -> Vec<&mut String> {
        std::iter::once(&mut self.reference)
            .chain(
                self.variants
                    .iter_mut()
                    .map(|variant| &mut variant.reference),
            )
            .collect()
    }

    pub fn validate(&self) -> Result<(), AudioError> {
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
