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
#[path = "state/checkpoint.rs"]
pub(crate) mod checkpoint;

#[cfg(test)]
#[path = "state/transitions.rs"]
pub(crate) mod transitions;

#[cfg(test)]
#[path = "state/commands.rs"]
pub(crate) mod commands;

#[cfg(test)]
#[path = "state/effects.rs"]
pub(crate) mod effects;

#[cfg(test)]
use crate::config::AudioConfig;
#[cfg(test)]
use acacia_audio_core::{BusId, VoiceId};
#[cfg(test)]
use acacia_audio_mixer::mixer::limits::RenderLimits;
#[cfg(test)]
pub(crate) use acacia_audio_mixer::mixer::state::render::graph_clip::GraphClip;
#[cfg(all(test, feature = "dimension-3d"))]
pub(crate) use acacia_audio_mixer::mixer::state::render::reflections::{
    ReflectionLimits, ReflectionStorage,
};
#[cfg(test)]
use acacia_audio_mixer::mixer::state::scratch::RenderScratch;
#[cfg(test)]
use acacia_audio_mixer::voice::source::VoiceState;
#[cfg(all(test, feature = "dimension-3d"))]
pub(crate) use render::reflections::RecordedReflections;
#[cfg(test)]
use std::sync::Arc;
