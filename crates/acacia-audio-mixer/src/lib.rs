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

pub mod backend;
pub mod command;
pub mod components;
pub mod config;
pub mod dsp;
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
pub use config::{AudioConfig, BusConfig};
#[cfg(feature = "wav")]
pub use mixer::capture::{AudioCaptureOptions, AudioCaptureStatus};
pub use mixer::compensation::{
    CompensationPreparation, LatencyCompensationState, LatencyCompensationStatus,
};
pub use mixer::graph::meter::BusMeterSnapshot;
pub mod buffering;
pub use buffering::AudioStreamBuffering;
pub use schema::{
    AmbisonicOrder, AudioObjectConfig, HdrConfig, HdrReleaseMode, SecondaryOutputConfig, hdr,
    output,
};
pub use state::options::{Placement, PlayOptions};
mod output_mode;
pub use backend::{AudioBackend, AudioBackendInfo};
pub use event::{
    ActiveSnapshot, AudioBusBindings, AudioSnapshotLoader, Automation, AutomationTarget,
    BlendedMix, BuiltinParameter, BusVolumeMix, ConcurrencyDucking, ConcurrencyRule,
    ConcurrencySettings, DuckingMode, EffectParamMix, MAX_CONCURRENCY_GROUPS, ParameterDefinition,
    ParameterFlags, ParameterKind, SnapshotData, TransitionLatePolicy, VirtualBehavior,
    VirtualSettings, VirtualSettingsInternal, automation, blend, bus_bindings, bus_meters,
    concurrency, ducking, labeled_parameter, parameter, transition_status, validate_group,
    validate_name, virtual_behavior,
};
pub use mixer::BusCpuCost;
pub use output_mode::AudioOutputMode;
pub use processor::{
    AudioPlugin, AudioPluginId, AudioProcessor, AudioProcessorId, AudioProcessorKind,
    AudioProcessorRegistry, AudioProcessors,
};
pub mod input;
pub use event::transition_status::TransitionPhase;
pub mod channels;
pub use channels::soundfield::PreparedAmbisonic;
mod hdr_inspection;
pub use hdr_inspection::BusHdrInspection;

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;

#[cfg(feature = "ffi")]
pub mod ffi;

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
