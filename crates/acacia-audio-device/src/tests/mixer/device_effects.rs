//! Native, typed and data-carrying effects on a mixer driven by an
//! `AudioState`, next to the voice effects that state owns.

use crate::AudioState;
use crate::control_host::DeviceHost;
use acacia_audio_clock::AudioFade;
use acacia_audio_core::{AudioError, AudioSpeakerLayout, clip::AudioClip};
use acacia_audio_effects::effects::AudioEffectParameterInfo;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_mixer_control::control::custom_effect_workload::{Harness, MASTER, config, override_gain};
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};
use std::sync::Arc;

mod native_processors;
mod parameter_memory;
mod typed_parameters;

/// A mixer on `layout` whose master bus plays a looped clip of ones at 1 kHz
/// from the returned state. Dropping the state stops the clip.
fn harness(layout: AudioSpeakerLayout) -> (Harness<DeviceHost>, AudioState) {
    let config = AudioMixerSettings {
        mix_layout: Some(layout),
        ..config()
    };
    let (sender, receiver) = crossbeam_channel::bounded(32);
    let mut audio = AudioState::new(sender, &config);
    let mut harness = Harness::from_parts(audio.mixer_parts(), receiver, &config);
    let clip = AudioClip::buffered(Arc::from([1.0; 4]), 1_000, 1, 4, 0.004);
    let looping = AudioPlayOptions {
        looping: true,
        ..Default::default()
    };
    audio.play(&clip, &looping).unwrap();
    harness.drain();
    (harness, audio)
}
