//! Internal building block of `acacia-audio`; not a stable API.
//! Games use the `acacia-audio` facade.

#![cfg_attr(
    all(target_arch = "wasm32", feature = "web-worklet", target_feature = "atomics"),
    feature(stdarch_wasm_atomic_wait)
)]

#[cfg(feature = "native-scripts")]
pub mod engine;
pub mod event;

pub mod inspection;
pub use inspection::{
    AUDIO_EDIT_RESULT_ENTITY, AUDIO_INSPECTION_DOMAIN, AUDIO_SNAPSHOT_ENTITY, AudioBeatInspection,
    AudioBuiltinParameterInspection, AudioEventInspection, AudioEventParameterInspection, AudioEventsInspection,
    AudioInspection, AudioInspectionError, AudioInspectionProvider, AudioListenerInspection, AudioLiveCaptureResource,
    AudioObjectInspection, AudioPluginInspection, AudioProcessorInspection, AudioProcessorsInspection,
    BusAnalysisInspection, DeliveryInspection, HapticBusInspection, ListenerReverbBusTarget,
    ListenerReverbZoneContribution, ListenerSpatialInspection, LoudnessInspection, MAX_AUDIO_INSPECTION_BYTES,
    MAX_AUDIO_LIVE_EDIT_BYTES, MAX_SPECTRUM_BANDS, MixInspection, OutputInspection, ReflectInspection,
    ReverbBusSlotInspection, RoomPortalInspection, RoomPortalRouteInspection, STALE_AUDIO_RUNTIME_PREFIX,
    ScopedAudioEdit, SecondaryOutputInspection, SpatialInspection, SpectrumInspection, SyncInspection,
    VoiceContributionInspection, VoicePathInspection, apply_audio_command_json, apply_audio_command_result,
    audio_inspection_provider, audio_runtime_id, capture_audio_inspection, decode_audio_command_records,
    decode_audio_inspection_record, encode_audio_edit, encode_scoped_audio_edit, is_stale_audio_runtime_error,
};
pub mod live_update;
pub use live_update::{AudioLiveCaptureHost, AudioLiveContext, AudioLiveEdit, AudioLiveEditResult};

pub mod plugin;
mod session;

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
#[path = "workloads/codec_seek.rs"]
pub mod codec_seek_workload;

pub use event::AudioBusBindingInspection;
pub use event::AudioStateGroupInspection;
#[cfg(feature = "native-scripts")]
pub use event::{
    AudioClockScriptExt, AudioEventInstance, AudioEventScriptExt, AudioEventStopped, AudioMarker,
    AudioModulationScriptExt, AudioSubscription, AudioSyncScriptExt,
};
pub use event::{AudioEventPlayOptions, AudioEvents, EventInstance, EventState};
#[cfg(all(feature = "native-scripts", any(feature = "dimension-2d", feature = "dimension-3d")))]
pub use event::{AudioSourceScriptExt, AudioSpawnScriptExt};

pub use event::{AudioOwnerId, AudioOwnerInspection, AudioOwnerParameterInspection, DEFAULT_AUDIO_OWNER_BUDGET};

#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;

#[cfg(feature = "dimension-2d")]
pub use plugin::spawn_2d;
#[cfg(feature = "dimension-3d")]
pub use plugin::spawn_3d;
pub use plugin::{
    AudioPlugin, AudioSpawnOptions, refresh_audio_mixer_state, stop_active_audio_voices, switch_audio_output_device,
    switch_audio_output_mode,
};

#[cfg(test)]
use acacia_audio_capture_api::FadeState;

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

#[cfg(test)]
#[path = "tests/banks/language.rs"]
mod banks_language_tests;

#[cfg(test)]
#[path = "tests/event/schema/loaders.rs"]
mod event_schema_loaders_tests;

#[cfg(test)]
#[path = "tests/modulator_handles.rs"]
mod modulator_handles_tests;

#[cfg(test)]
#[path = "tests/output_haptics.rs"]
mod output_haptics_tests;

#[cfg(all(test, feature = "dimension-3d"))]
#[path = "tests/output_objects.rs"]
mod output_objects_tests;

#[cfg(all(test, not(any(target_os = "ios", target_arch = "wasm32"))))]
#[path = "tests/output_secondary.rs"]
mod output_secondary_tests;

#[cfg(test)]
#[path = "tests/clock/beat_clock/mod.rs"]
mod clock_beat_clock_tests;

#[cfg(all(test, feature = "wav", not(target_arch = "wasm32")))]
#[path = "tests/mixer/state/realtime.rs"]
mod mixer_state_realtime_tests;

#[cfg(test)]
#[path = "tests/input/inspection.rs"]
mod input_inspection_tests;

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
#[path = "tests/processor/plugin_inspection.rs"]
mod processor_plugin_inspection_tests;

#[cfg(test)]
#[path = "tests/command_capture/container.rs"]
mod command_capture_container_tests;

#[cfg(all(test, feature = "wav"))]
#[path = "tests/mixer/capture_manual.rs"]
mod mixer_capture_manual_tests;

#[cfg(all(test, feature = "dimension-3d"))]
#[path = "tests/command_capture/reflect_inspection.rs"]
mod command_capture_reflect_inspection_tests;

#[cfg(test)]
#[path = "tests/mixer/hdr_live_edit.rs"]
mod mixer_hdr_live_edit_tests;

#[cfg(test)]
#[path = "tests/source_graph_cost.rs"]
mod source_graph_cost_tests;
