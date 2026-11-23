//! Internal building block of `acacia-audio`; not a stable API.
//! Games use the `acacia-audio` facade.

#![cfg_attr(
    all(
        target_arch = "wasm32",
        feature = "web-worklet",
        target_feature = "atomics"
    ),
    feature(stdarch_wasm_atomic_wait)
)]

#[cfg(all(test, feature = "ffi"))]
extern crate self as acacia_audio_event;

#[cfg(test)]
mod analysis;

#[cfg(test)]
mod bank;

#[cfg(test)]
mod clock;
#[cfg(test)]
mod config;
#[cfg(test)]
mod dsp;
pub mod event;
#[cfg(test)]
mod schema;

#[cfg(feature = "ffi")]
pub mod ffi;
#[cfg(test)]
mod input;
pub mod inspection;
pub use inspection::{
    AudioBeatInspection, AudioBuiltinParameterInspection, AudioEventInspection,
    AudioEventParameterInspection, AudioEventsInspection, AudioInspection, AudioListenerInspection,
    AudioObjectInspection, AudioPluginInspection, AudioProcessorInspection,
    AudioProcessorsInspection, BusAnalysisInspection, DeliveryInspection, HapticBusInspection,
    LoudnessInspection, MAX_AUDIO_INSPECTION_BYTES, MAX_SPECTRUM_BANDS, MixInspection,
    OutputInspection, ReflectInspection, SecondaryOutputInspection, SpectrumInspection,
    SyncInspection, VoiceContributionInspection, VoicePathInspection,
};
pub mod live_update;
pub use live_update::{
    AudioLiveCaptureHost, AudioLiveCommand, AudioLiveContext, AudioLiveEdit, AudioLiveEditResult,
    AudioLiveErrorCode, AudioLiveOutcome, AudioLiveRequest, AudioLiveResponse, AudioLiveSession,
    MAX_AUDIO_LIVE_REQUEST_BYTES,
};
#[cfg(not(target_arch = "wasm32"))]
pub use live_update::{AudioLiveUpdate, AudioLiveUpdateOptions, AudioLiveUpdateStatus};
#[cfg(test)]
mod command_capture;

#[cfg(test)]
mod midi;
#[cfg(test)]
mod mixer;

#[cfg(test)]
mod pcm;
pub mod plugin;
#[cfg(test)]
mod preset;
#[cfg(test)]
mod processor;
mod session;
#[cfg(test)]
mod source_graph;
#[cfg(test)]
mod state;

#[cfg(test)]
mod stream;
#[cfg(test)]
mod voice;

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;

#[cfg(test)]
#[path = "tests/support/typed_effect.rs"]
pub(crate) mod test_effect;

#[cfg(all(
    test,
    not(target_arch = "wasm32"),
    feature = "opus",
    feature = "flac",
    feature = "wav"
))]
#[path = "tests/codec_reference.rs"]
mod codec_reference;

#[cfg(all(
    not(target_arch = "wasm32"),
    feature = "wav",
    feature = "flac",
    any(test, feature = "benchmarks")
))]
#[doc(hidden)]
#[path = "workloads/codec_seek.rs"]
pub mod codec_seek_workload;

pub use event::AudioBusBindingInspection;
pub use event::AudioStateGroupInspection;
pub use event::{AudioEvents, EventInstance, EventState};

pub use event::{
    AudioOwnerId, AudioOwnerInspection, AudioOwnerParameterInspection, DEFAULT_AUDIO_OWNER_BUDGET,
};

#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;

pub use plugin::{
    AudioPlugin, refresh_audio_mixer_state, stop_active_audio_voices, switch_audio_output_device,
    switch_audio_output_mode,
};

#[cfg(test)]
use acacia_audio_mixer::voice::fade::state::FadeState;

#[cfg(test)]
#[path = "tests/integration/mod.rs"]
pub(crate) mod integration;

#[cfg(any(
    test,
    all(
        not(target_arch = "wasm32"),
        feature = "benchmarks",
        feature = "wav",
        feature = "flac"
    )
))]
pub(crate) mod workloads;
