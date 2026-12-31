//! Internal building block of `acacia-audio`; not a stable API.
//! Games use the `acacia-audio` facade.

pub mod backend;
pub mod command;
pub mod components;
pub mod config;
pub mod effects;
pub mod engine;
pub mod event;
pub mod graph_runtime;
pub mod mixer;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub mod node_descriptors;
pub mod preset;
pub mod processor;
pub mod processor_snapshot;
pub mod schema;
pub mod spatial;
pub mod state;

pub use command::AudioCommand;
pub use command::VoiceStart;
pub use config::{AudioBusConfig, AudioMixerSettings};
#[cfg(feature = "wav")]
pub use mixer::capture::{AudioCaptureOptions, AudioCaptureStatus};
pub use mixer::compensation::{CompensationPreparation, LatencyCompensationState, LatencyCompensationStatus};
pub use mixer::graph::meter::BusMeterSnapshot;
pub mod buffering;
pub use buffering::AudioStreamBuffering;
pub use schema::{
    AmbisonicOrder, AudioHdrConfig, AudioHdrReleaseMode, AudioObjectConfig, SecondaryOutputConfig, hdr, output,
};
pub use state::options::{AudioPlacement, AudioPlayOptions};
mod output_mode;
pub use backend::{AudioBackend, AudioBackendError, AudioBackendInfo};
pub use event::{
    ActiveSnapshot, AudioBusBindings, AudioConcurrencyDucking, AudioConcurrencyRule, AudioConcurrencySettings,
    AudioDuckingMode, AudioEventParameterFlags, AudioEventParameterInfo, AudioSnapshot, AudioSnapshotLoader,
    AudioTransitionLatePolicy, Automation, AutomationTarget, BlendedMix, BuiltinParameter, BusVolumeMix,
    EffectParamMix, MAX_CONCURRENCY_GROUPS, ParameterKind, VirtualBehavior, VirtualSettings, VirtualSettingsInternal,
    automation, blend, bus_bindings, bus_meters, concurrency, ducking, labeled_parameter, parameter, transition_status,
    validate_group, validate_name, virtual_behavior,
};
pub use mixer::BusCpuCost;
pub use mixer::reverb_telemetry::{ReverbBusSlotTelemetry, ReverbSendTelemetry};
pub use output_mode::AudioOutputMode;
pub use processor::{
    AudioPlugin, AudioPluginId, AudioProcessor, AudioProcessorId, AudioProcessorKind, AudioProcessorRegistry,
    AudioProcessors,
};
pub mod input;
pub use event::transition_status::AudioTransitionPhase;
pub mod channels;
pub use channels::soundfield::PreparedAmbisonic;
mod hdr_inspection;
pub use hdr_inspection::BusHdrInspection;

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;

#[cfg(test)]
use mixer::MixerEngine;

#[cfg(test)]
#[path = "tests/analysis/analyzer.rs"]
mod analyzer_tests;

pub use event::bus_meters::{AudioBusMeter, AudioBusMeterInspection};

pub use event::snapshot;

#[cfg(test)]
#[path = "tests/voice/group_storage.rs"]
mod voice_group_storage_tests;

#[cfg(test)]
#[path = "tests/voice/delivery.rs"]
mod voice_delivery_tests;

#[cfg(all(test, feature = "wav"))]
#[path = "tests/stream/set.rs"]
mod stream_set_tests;
