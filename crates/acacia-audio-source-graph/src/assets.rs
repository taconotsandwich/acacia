use super::definition::{AudioSourceGraphDefinition, SourceGraphNodeKind};
use crate::AudioEffectLookup;
use acacia_audio_clock::ports::ControlHost;
use acacia_audio_core::GraphErrorInternal;
use acacia_audio_core::engine::AssetReferences;
use acacia_audio_core::engine::ValidateAt;
use std::sync::Arc;

use acacia_binary::{Value, binary_value};
use acacia_loader::{AssetError, AssetLoader, LoadContext};

use super::AudioGraphLayout;
use acacia_audio_core::AudioClip;
use acacia_audio_core::GraphError;

impl<H: ControlHost> AudioSourceGraphDefinition<H> {
    pub(crate) fn from_value(value: Value) -> Result<Self, GraphError> {
        let definition: Self =
            acacia_binary::from_value(value).map_err(|error| GraphError::new(None, None, error.to_string()))?;
        definition.validate_structure()?;
        Ok(definition)
    }

    pub(crate) fn from_runtime_bytes(bytes: &[u8]) -> Result<Self, GraphError> {
        let value = binary_value::decode(bytes).map_err(|error| GraphError::new(None, None, error.to_string()))?;
        Self::from_value(value)
    }

    pub(crate) fn to_runtime_bytes(&self) -> Result<Vec<u8>, GraphError> {
        self.validate_structure()?;
        let value = acacia_binary::to_value(self).map_err(|error| GraphError::new(None, None, error.to_string()))?;
        binary_value::encode(&value).map_err(|error| GraphError::new(None, None, error.to_string()))
    }
    /// Resolves clip references on the control thread. The closure can use an
    /// asset server or in-memory clips; absent/not-yet-loaded assets are errors.
    pub fn validate_assets(
        &self,
        processors: Option<&dyn AudioEffectLookup>,
        sample_rate: u32,
        resolve: impl FnMut(&str) -> Option<Arc<AudioClip>>,
    ) -> Result<AudioGraphLayout, GraphError> {
        self.check_assets(self.validate(processors)?, sample_rate, resolve)
    }

    pub(super) fn check_assets(
        &self,
        layout: AudioGraphLayout,
        sample_rate: u32,
        mut resolve: impl FnMut(&str) -> Option<Arc<AudioClip>>,
    ) -> Result<AudioGraphLayout, GraphError> {
        if sample_rate == 0 {
            return Err(GraphError::new(None, None, "mixer sample rate must be positive"));
        }
        for node in &self.nodes {
            let fail = |pin, message| GraphError::new(Some(node.id), Some(pin), message);
            let reference = match &node.kind {
                SourceGraphNodeKind::Clip { clip, .. } | SourceGraphNodeKind::Granular { clip, .. } => {
                    Some(("clip", clip))
                }
                #[cfg(feature = "convolution")]
                SourceGraphNodeKind::Effect { effect, .. } => match &effect.effect {
                    acacia_audio_voice::voice::preset::EffectDefinition::BuiltIn(
                        acacia_audio_effects::AudioEffectConfig::ConvolutionReverb { ir, .. },
                    ) => Some(("effect.ir", ir)),
                    _ => None,
                },
                SourceGraphNodeKind::Oscillator { options } => {
                    options
                        .validate_at(sample_rate)
                        .map_err(|error| fail("frequency", error.to_string()))?;
                    None
                }
                _ => None,
            };
            let Some((pin, reference)) = reference else {
                continue;
            };
            let clip =
                resolve(reference).ok_or_else(|| fail(pin, format!("missing or unloaded clip '{reference}'")))?;
            acacia_audio_core::validate_clip(&clip, sample_rate).map_err(|error| fail(pin, error.to_string()))?;
            match &node.kind {
                SourceGraphNodeKind::Clip { channels, .. } if clip.channels != *channels => {
                    return Err(fail(
                        "channels",
                        format!("clip has {} channels, pin declares {channels}", clip.channels),
                    ));
                }
                SourceGraphNodeKind::Granular { .. } => {
                    acacia_audio_voice::voice::granular::validate_clip(&clip)
                        .map_err(|error| fail(pin, error.to_string()))?;
                }
                #[cfg(feature = "convolution")]
                SourceGraphNodeKind::Effect { channels, .. } => {
                    if !matches!(
                        acacia_audio_core::engine::clip_data(&clip),
                        acacia_audio_core::AudioClipData::Buffer(samples) if !samples.is_empty()
                    ) {
                        return Err(fail(pin, "impulse response must contain nonempty buffered PCM".into()));
                    }
                    if clip.channels != 1 && clip.channels != *channels {
                        return Err(fail(
                            pin,
                            "impulse response must be mono or match the effect channel count".into(),
                        ));
                    }
                }
                _ => {}
            }
        }
        Ok(layout)
    }
}

impl<H: ControlHost> AssetReferences for AudioSourceGraphDefinition<H> {
    fn asset_references(&self) -> impl Iterator<Item = &str> {
        self.nodes.iter().filter_map(|node| match &node.kind {
            SourceGraphNodeKind::Clip { clip, .. } | SourceGraphNodeKind::Granular { clip, .. } => Some(clip.as_str()),
            #[cfg(feature = "convolution")]
            SourceGraphNodeKind::Effect { effect, .. } => {
                if let acacia_audio_voice::voice::preset::EffectDefinition::BuiltIn(
                    acacia_audio_effects::AudioEffectConfig::ConvolutionReverb { ir, .. },
                ) = &effect.effect
                {
                    Some(ir.as_str())
                } else {
                    None
                }
            }
            _ => None,
        })
    }

    fn asset_references_mut(&mut self) -> Vec<&mut String> {
        let mut references = Vec::new();
        for node in &mut self.nodes {
            match &mut node.kind {
                SourceGraphNodeKind::Clip { clip, .. } | SourceGraphNodeKind::Granular { clip, .. } => {
                    references.push(clip)
                }
                #[cfg(feature = "convolution")]
                SourceGraphNodeKind::Effect { effect, .. } => {
                    if let acacia_audio_voice::voice::preset::EffectDefinition::BuiltIn(
                        acacia_audio_effects::AudioEffectConfig::ConvolutionReverb { ir, .. },
                    ) = &mut effect.effect
                    {
                        references.push(ir);
                    }
                }
                _ => {}
            }
        }
        references
    }
}

pub struct SourceGraphLoader;

impl AssetLoader for SourceGraphLoader {
    type Asset = super::AudioSourceGraphDefinition;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<Self::Asset, AssetError> {
        super::AudioSourceGraphDefinition::from_runtime_bytes(bytes)
            .map_err(|error| AssetError::Deserialize(error.to_string()))
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}
