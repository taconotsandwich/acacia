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

pub mod components;
pub mod event;

#[cfg(feature = "ffi")]
pub mod ffi;
pub mod inspection;
pub use inspection::{
    AudioBusInspection, AudioEffectInspection, AudioEffectParameterInspection, AudioVcaInspection,
    AudioVoiceInspection, effect_snapshot,
};
pub mod command_capture;

pub use command_capture::RecordedMixerState;
pub use command_capture::RecordedMixerVoice;

pub use command_capture::{
    AudioCommandCapture, AudioCommandCaptureLog, AudioCommandRecord, AudioCommandReplay,
    RecordedAudioCommand, RecordedPlayback, RecordedSource,
};
pub use command_capture::{RecordedGraph, RecordedGraphReplacement, RecordedGraphReplacementState};

pub use command_capture::RecordedVoiceGroup;
pub use command_capture::{RecordedPreparedVoice, RecordedTransition};

pub mod midi;
pub mod mixer;
pub use midi::{
    MidiAccessState, MidiAccessStatus, MidiDevices, MidiDirection, MidiDispatch, MidiFileDispatch,
    MidiFilePlayback, MidiFilePlaybackStatus, MidiInput, MidiInputEvent, MidiInputEventInfo,
    MidiInputOptions, MidiInputStatus, MidiOutput, MidiOutputStatus, MidiPortInfo, MidiQueueStatus,
    MidiScheduleId, MidiScheduler,
};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub mod node_descriptors;
pub mod plugin;
pub mod processor;
pub mod source_graph;
pub mod state;

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;

#[cfg(test)]
#[path = "tests/support/typed_effect.rs"]
pub(crate) mod test_effect;

#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;

pub use components::{
    AudioListener2D, AudioListener3D, AudioSource2D, AudioSource3D, AudioSourceComponent,
    AudioSourceSettings,
};

pub use mixer::AudioMixer;

pub use mixer::control::Sidechain;
pub use mixer::{control::BusInfo, control::VcaInfo};
#[cfg(feature = "dimension-2d")]
pub use node_descriptors::{
    register_audio_listener2d_descriptor, register_audio_source2d_descriptor,
};
#[cfg(feature = "dimension-3d")]
pub use node_descriptors::{
    register_audio_listener3d_descriptor, register_audio_source3d_descriptor,
};
pub use source_graph::AudioPlayable;

pub use source_graph::SourceGraphDefinition;
pub use source_graph::SourceGraphNode;
pub use source_graph::SourceGraphNodeKind;

pub use state::output::HapticMotors;
pub use state::{AudioSourceDomain, AudioSourceKey, AudioSourceTracking, AudioState};

#[cfg(any(test, feature = "test-support"))]
pub use mixer::control::custom_effect_workload;

#[cfg(test)]
#[path = "tests/reverb_zone_render.rs"]
pub(crate) mod reverb_zone_render_tests;

pub use event::{
    AudioNotice, ConcurrencyDecision, ConcurrencyDecisionKind, ConcurrencyDiagnostics,
    ConcurrencyPlayback, ConcurrencyReason, ConcurrencyScope, concurrency, ducking, notices,
};

pub mod pcm;

pub mod preset;

pub mod control_host;
