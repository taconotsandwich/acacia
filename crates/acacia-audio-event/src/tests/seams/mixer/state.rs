#[cfg(test)]
#[path = "../../mixer/state/mod.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "state/render.rs"]
pub(crate) mod render;

#[cfg(test)]
#[path = "state/virtualization.rs"]
pub(crate) mod virtualization;

#[cfg(test)]
use acacia_audio_core::{BusId, VoiceId};
#[cfg(test)]
use acacia_audio_mixer::config::AudioConfig;
#[cfg(test)]
use acacia_audio_mixer::mixer::limits::RenderLimits;

#[cfg(test)]
use acacia_audio_mixer::mixer::state::scratch::RenderScratch;
#[cfg(test)]
use acacia_audio_mixer::voice::source::VoiceState;

#[cfg(test)]
use std::sync::Arc;
