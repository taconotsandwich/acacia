//! Internal building block of `acacia-audio`; not a stable API.
//! Games use the `acacia-audio` facade.

pub type AudioBanks = acacia_audio_bank::AudioBanks<control_host::DeviceHost>;
pub type AudioBankAsset = acacia_audio_bank::AudioBankAsset<control_host::DeviceHost>;
pub type AudioBankLease = acacia_audio_bank::AudioBankLease<control_host::DeviceHost>;
pub type AudioMixer = acacia_audio_mixer_control::control::AudioMixer<control_host::DeviceHost>;

pub mod engine;
pub mod event;

pub mod command_capture;

pub use command_capture::RecordedMixerState;
pub use command_capture::RecordedMixerVoice;

pub use command_capture::{
    AudioCommandCapture, AudioCommandCaptureLog, AudioCommandRecord, AudioCommandReplay, RecordedAudioCommand,
    RecordedPlayback, RecordedSource,
};
pub use command_capture::{RecordedGraph, RecordedGraphReplacement, RecordedGraphReplacementState};

pub use command_capture::RecordedVoiceGroup;
pub use command_capture::{RecordedPreparedVoice, RecordedTransition};

pub mod handles;
pub mod mixer;
pub mod plugin;
pub mod processor;
pub mod source_graph;
pub mod state;

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;

#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;

pub use source_graph::AudioPlayable;

pub use source_graph::AudioSourceGraphDefinition;
pub use source_graph::SourceGraphNode;
pub use source_graph::SourceGraphNodeKind;

pub use state::output::HapticMotors;
pub use state::{Audio, AudioSourceDomain, AudioSourceKey, AudioSourceTracking, AudioState};

#[cfg(test)]
#[path = "tests/reverb_zone_render.rs"]
pub(crate) mod reverb_zone_render_tests;

pub use event::{
    AudioConcurrencyDecision, AudioConcurrencyDecisionKind, AudioConcurrencyPlayback, AudioConcurrencyReason,
    AudioConcurrencyScope, ConcurrencyDiagnostics, concurrency, ducking, notices,
};

pub mod pcm;

pub mod control_host;

#[cfg(test)]
#[path = "tests/analysis/mod.rs"]
mod analysis_tests;

#[cfg(test)]
#[path = "tests/analysis/memory.rs"]
mod analysis_memory_tests;

#[cfg(all(test, feature = "analysis"))]
#[path = "tests/analysis/memory_spectral.rs"]
mod analysis_memory_spectral_tests;

#[cfg(test)]
#[path = "tests/config/mod.rs"]
mod config_tests;

#[cfg(test)]
#[path = "tests/input/mod.rs"]
mod input_tests;

#[cfg(test)]
#[path = "tests/midi/sampler.rs"]
mod midi_sampler_tests;

#[cfg(test)]
#[path = "tests/automation_memory.rs"]
mod automation_memory_tests;

#[cfg(test)]
#[path = "tests/clock/deadline.rs"]
mod clock_deadline_tests;

#[cfg(test)]
#[path = "tests/effects/effect_memory.rs"]
mod effect_memory_tests;

#[cfg(test)]
#[path = "tests/preset_registered.rs"]
mod preset_registered_tests;

#[cfg(all(test, feature = "wav", not(target_arch = "wasm32")))]
#[path = "tests/stream/restart.rs"]
mod stream_restart_tests;

#[cfg(all(test, feature = "wav", not(target_arch = "wasm32")))]
#[path = "tests/stream/prefetch.rs"]
mod stream_prefetch_tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "tests/stream/worker.rs"]
mod stream_worker_tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "tests/stream/worker_memory.rs"]
mod stream_worker_memory_tests;

#[cfg(test)]
#[path = "tests/channel_voice.rs"]
mod channel_voice_tests;

#[cfg(test)]
#[path = "tests/voice/granular.rs"]
mod voice_granular_tests;

#[cfg(test)]
#[path = "tests/voice/modulation.rs"]
mod voice_modulation_tests;

#[cfg(test)]
#[path = "tests/voice/monitor.rs"]
mod voice_monitor_tests;

#[cfg(test)]
#[path = "tests/voice/oscillator.rs"]
mod voice_oscillator_tests;
