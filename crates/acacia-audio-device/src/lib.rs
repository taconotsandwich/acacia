//! Internal building block of `acacia-audio`; not a stable API.
//! Games use the `acacia-audio` facade.

#[cfg(feature = "test-support")]
macro_rules! test_access {
 ($(#[$attr:meta])* $vis:vis $kind:ident $($rest:tt)*) => {$(#[$attr])* pub $kind $($rest)*};
}
#[cfg(not(feature = "test-support"))]
macro_rules! test_access {
 ($(#[$attr:meta])* $vis:vis $kind:ident $($rest:tt)*) => {$(#[$attr])* $vis $kind $($rest)*};
}

pub type AudioBanks = acacia_audio_bank::AudioBanks<control_host::DeviceHost>;
pub type AudioBankAsset = acacia_audio_bank::AudioBankAsset<control_host::DeviceHost>;
pub type AudioBankLease = acacia_audio_bank::AudioBankLease<control_host::DeviceHost>;
pub type AudioMixer = acacia_audio_mixer_control::control::AudioMixer<control_host::DeviceHost>;

pub mod event;

pub mod command_capture;
#[cfg(feature = "ffi")]
pub mod ffi;

pub use command_capture::RecordedMixerState;
pub use command_capture::RecordedMixerVoice;

pub use command_capture::{
    AudioCommandCapture, AudioCommandCaptureLog, AudioCommandRecord, AudioCommandReplay,
    RecordedAudioCommand, RecordedPlayback, RecordedSource,
};
pub use command_capture::{RecordedGraph, RecordedGraphReplacement, RecordedGraphReplacementState};

pub use command_capture::RecordedVoiceGroup;
pub use command_capture::{RecordedPreparedVoice, RecordedTransition};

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

pub use source_graph::SourceGraphDefinition;
pub use source_graph::SourceGraphNode;
pub use source_graph::SourceGraphNodeKind;

pub use state::output::HapticMotors;
pub use state::{AudioSourceDomain, AudioSourceKey, AudioSourceTracking, AudioState};

#[cfg(test)]
#[path = "tests/reverb_zone_render.rs"]
pub(crate) mod reverb_zone_render_tests;

pub use event::{
    AudioNotice, ConcurrencyDecision, ConcurrencyDecisionKind, ConcurrencyDiagnostics,
    ConcurrencyPlayback, ConcurrencyReason, ConcurrencyScope, concurrency, ducking, notices,
};

pub mod pcm;

pub mod control_host;
