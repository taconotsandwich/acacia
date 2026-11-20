#[cfg(test)]
#[path = "../tests/preset_registered.rs"]
pub(crate) mod tests;

#[cfg(test)]
use crate::processor::AudioProcessors;
#[cfg(test)]
use crate::{DspValue, EffectDefinition, EffectPreset, RenderLimits};
