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

#[cfg(feature = "test-support")]
macro_rules! test_access {
 ($(#[$attr:meta])* $vis:vis $kind:ident $($rest:tt)*) => {$(#[$attr])* pub $kind $($rest)*};
}
#[cfg(not(feature = "test-support"))]
macro_rules! test_access {
 ($(#[$attr:meta])* $vis:vis $kind:ident $($rest:tt)*) => {$(#[$attr])* $vis $kind $($rest)*};
}

pub use bank::{
    AudioBankAsset, AudioBankAssetKind, AudioBankId, AudioBankInfo, AudioBankLease,
    AudioBankLoadOptions, AudioBanks, MAX_AUDIO_BANK_ASSETS, MAX_AUDIO_BANKS,
};

pub mod clock;
pub mod components;
pub mod devices;
pub mod event;
pub mod schema;

pub use schema::{
    AudioConversionProfile, AudioConversionProfileLoader, AudioConversionSettings,
    AudioConversionTarget, AudioLanguageVariant, AudioLanguageVariants,
    AudioLanguageVariantsLoader, AudioReflectSettingsLoader, AudioStateEntry, AudioStateGroup,
    AudioStateGroupLoader, AudioStateTransition, AudioSurfaceMaterialLoader, CONVERSION_TARGETS,
    ChildOptions, DIALOGUE_WILDCARD, DialogueEntry, DialogueEvent, LayerCrossfade,
    MidiSamplerDocument, MidiSamplerDocumentLoader, MusicPlaylist, MusicRuleMatch,
    MusicSwitchContainer, MusicSync, MusicTransitionRule, PlaylistItem, SegmentCues, SequenceMode,
    SequenceSettings, Stinger, StingerTable, SwitchCase, SwitchContainer, TimelineTempo,
    conversion, loaders, localization, midi_sampler, state_group,
};
#[cfg(feature = "ffi")]
pub mod ffi;
pub mod input;
pub mod inspection;
pub use inspection::{
    AudioBankAssetInspection, AudioBusInspection, AudioEffectInspection,
    AudioEffectParameterInspection, AudioVcaInspection, AudioVoiceInspection, effect_snapshot,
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
pub mod output;
pub mod plugin;
pub mod processor;
pub mod source_graph;
pub mod state;

/// The target rustflags an AudioWorklet build for the Web adds: atomics and
/// one imported, shared memory that the page and the worklet both use.
pub const WEB_WORKLET_RUSTFLAG: &str = "-C target-feature=+atomics,+bulk-memory,+mutable-globals -C link-arg=--shared-memory -C link-arg=--import-memory -C link-arg=--max-memory=2147483648 -C link-arg=--export=__wasm_init_tls -C link-arg=--export=__tls_size -C link-arg=--export=__tls_align -C link-arg=--export=__tls_base";

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;

#[cfg(test)]
#[path = "tests/support/typed_effect.rs"]
pub(crate) mod test_effect;

#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;

pub use crate::clock::beat_clock::BeatClock;
pub use components::{
    AudioListener2D, AudioListener3D, AudioSource2D, AudioSource3D, AudioSourceComponent,
    AudioSourceSettings,
};
pub use devices::{
    AudioDefaultDeviceChange, AudioDeviceInfo, AudioDeviceKind, AudioDeviceListChange,
    AudioDeviceUpdate, AudioDevices,
};
#[cfg(all(not(test), target_os = "android"))]
pub use input::set_android_activity;
pub use input::{
    AudioInput, AudioInputInspection, AudioInputMonitorOptions, AudioInputSession,
    AudioInputSessionId, AudioInputSessionInspection,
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
pub use output::{
    AUDIO_OUTPUT_PROBE_SAMPLE_RATE, AudioOutputFormat, AudioOutputStream, audio_has_error,
    probe_default_audio_output_device,
};
pub use session::{AudioSessionChange, AudioSessionReason, AudioSessionRecovery};
pub use source_graph::AudioPlayable;

pub use source_graph::SourceGraphDefinition;
pub use source_graph::SourceGraphNode;
pub use source_graph::SourceGraphNodeKind;

pub use state::output::HapticMotors;
pub use state::{AudioClock, AudioSourceDomain, AudioSourceKey, AudioSourceTracking, AudioState};

#[cfg(any(test, feature = "test-support"))]
pub use mixer::control::custom_effect_workload;

#[cfg(feature = "test-support")]
pub mod testing {

    /// Apply the production audio render worker's policy to this test thread.
    #[cfg(target_os = "macos")]
    pub fn configure_render_thread() -> Result<(), i32> {
        crate::output::configure_render_thread()
    }
}

#[cfg(test)]
#[path = "tests/reverb_zone_render.rs"]
pub(crate) mod reverb_zone_render_tests;

pub use event::{
    AudioEventDefinition, AudioEventLoader, AudioNotice, ConcurrencyDecision,
    ConcurrencyDecisionKind, ConcurrencyDiagnostics, ConcurrencyPlayback, ConcurrencyReason,
    ConcurrencyScope, EventCommand, EventLayer, EventTransition, Instrument, MAX_EVENT_NESTING,
    Marker, Region, SelectionMode, StealingMode, Timeline, TimelineAction, TransitionCondition,
    TransitionDestination, automation, child_options, command, concurrency, definition, dialogue,
    ducking, instrument, layer_crossfade, music_switch, notices, parameter_value, playlist,
    reference, selection, sequence, stinger, switch, tempo, time_stretch, timeline, transition,
};

pub mod bank;

#[cfg(target_os = "ios")]
pub mod apple_io;

pub mod device_config;

#[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
pub mod device_pcm;

pub mod pcm;

pub mod preset;

pub mod session;

#[cfg(all(target_os = "android", not(test)))]
mod android;

pub mod control_host;

#[cfg(any(test, all(not(target_arch = "wasm32"), feature = "benchmarks")))]
pub(crate) mod workloads;
