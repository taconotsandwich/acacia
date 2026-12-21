//! The systems that keep the device's mixer control current.

use crate::AudioMixer;
use crate::state::{Audio, AudioState};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal;

#[cfg(feature = "convolution")]
pub fn audio_impulse_response_update(
    mut mixer: acacia_ecs::ResMut<'_, AudioMixer>,
    mut audio: acacia_ecs::ResMut<'_, Audio>,
    assets: acacia_ecs::Res<'_, acacia_loader::AssetServer>,
) {
    let resolve = |path: &str| {
        if let Ok(id) = path.parse::<acacia_core::AssetId>() {
            return Ok(assets.load(id));
        }
        assets
            .load_key(path)
            .map_err(|error| acacia_audio_core::AudioError::Decode(error.to_string()))
    };
    mixer.update_impulse_responses(resolve);
    AudioState::of_mut(&mut audio).update_impulse_responses(resolve);
}

pub fn audio_pcm_update(
    mixer: Option<acacia_ecs::ResMut<'_, AudioMixer>>,
    audio: Option<acacia_ecs::ResMut<'_, Audio>>,
) {
    if let Some(mut mixer) = mixer {
        AudioMixerInternal::reap_pcm(&mut *mixer);
    }
    if let Some(mut audio) = audio {
        AudioState::of_mut(&mut audio).reap_pcm();
    }
}

#[cfg(test)]
#[path = "tests/mixer/compensation.rs"]
mod compensation_tests;

#[cfg(test)]
#[path = "tests/mixer/device_effects.rs"]
mod effect_tests;

#[cfg(all(test, feature = "convolution"))]
#[path = "tests/mixer/impulse_layout.rs"]
mod impulse_layout_tests;

#[cfg(test)]
#[path = "tests/mixer/latency.rs"]
mod latency_tests;

#[cfg(test)]
#[path = "tests/mixer/modulation.rs"]
mod modulation_tests;

#[cfg(test)]
#[path = "tests/mixer/preset.rs"]
mod preset_tests;

#[cfg(test)]
#[path = "tests/mixer/routing_memory.rs"]
mod routing_memory_tests;

#[cfg(test)]
#[path = "tests/mixer/state/mod.rs"]
mod state_tests;

#[cfg(test)]
#[path = "tests/mixer/hdr.rs"]
mod hdr_tests;

#[cfg(test)]
#[path = "tests/spatial/layout_render.rs"]
mod spatial_layout_render_tests;

#[cfg(test)]
#[path = "tests/spatial/surround_render.rs"]
mod spatial_surround_render_tests;

#[cfg(test)]
#[path = "tests/mixer/virtualization.rs"]
mod virtualization_tests;

#[cfg(test)]
#[path = "tests/mixer/snapshots.rs"]
mod snapshots_tests;

#[cfg(test)]
#[path = "tests/mixer/snapshots/memory.rs"]
mod snapshots_memory_tests;

#[cfg(test)]
#[path = "tests/mixer/snapshot_memory.rs"]
mod snapshot_memory_tests;

#[cfg(test)]
#[path = "tests/mixer/graph.rs"]
mod graph_tests;

#[cfg(all(test, feature = "wav"))]
#[path = "tests/mixer/capture_memory.rs"]
mod capture_memory_tests;

#[cfg(test)]
#[path = "tests/mixer/compensation_memory.rs"]
mod compensation_memory_tests;

#[cfg(all(test, feature = "wav"))]
#[path = "tests/mixer/capture.rs"]
mod capture_tests;
