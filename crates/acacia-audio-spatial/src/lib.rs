//! Internal building block of `acacia-audio`; not a stable API.
//! Games use the `acacia-audio` facade.

#![forbid(unsafe_code)]

pub mod ambisonic;
pub mod engine;
pub mod geometry;
pub mod reverb_inspect;
pub mod reverb_send;
pub mod reverb_snapshot;
pub mod schema;
pub mod spatial;

mod spatial_params;

pub use acacia_zone::ZoneLayerMask;
pub use ambisonic::{AudioAmbisonicOptions, AudioAmbisonicSpace};
pub use geometry::{
    AudioGeometryDimension, AudioGeometryOcclusion, AudioGeometryOcclusionState, AudioGeometryOcclusionStatus,
};
pub use reverb_inspect::{ListenerReverbInspection, ReverbZoneContribution};
pub use reverb_send::{AudioReverbSend, AudioZoneBindings, MAX_LISTENER_MASK, MAX_REVERB_BUSES};
pub use reverb_snapshot::{
    MAX_PARRY_STACK_DEPTH, PreparedAudioReverbZones, RecordedAudioReverbZones, RecordedAudioSendPayload, ZoneMix,
    compile_audio_reverb_zones,
};
#[cfg(feature = "dimension-2d")]
pub use reverb_snapshot::{RecordedAudioRoomSend2D, RecordedAudioSoftSend2D};
#[cfg(feature = "dimension-3d")]
pub use reverb_snapshot::{RecordedAudioRoomSend3D, RecordedAudioSoftSend3D};
pub use schema::{
    AudioDiffractionSettings, AudioListener2D, AudioListener3D, AudioPortal, AudioReflectSettings, AudioRoom,
    AudioSurface, AudioSurfaceMaterial, AudioSurfaceMaterialDefinition, MultiPositionEmitter, MultiPositionMode,
};
pub use spatial::PreparedAttenuation;
pub use spatial::hrtf::{BuiltInSpatializer, HrtfSpatializer, PanningSpatializer};
#[cfg(feature = "hrtf")]
pub use spatial::hrtf::{HrtfDataset, HrtfMeasurement, MeasuredHrtf};
pub use spatial::listeners::{
    AudioListener, AudioListenerBlend, AudioListenerSelection, ListenerSet, ListenerZoneFilter, MAX_LISTENERS,
};
pub use spatial::renderers::PreparedSpatializers;
pub use spatial::spatializer::AudioSpatializer;
pub use spatial::{
    attenuation::{AudioAttenuation, AudioAttenuationMode},
    cone::AudioCone,
    doppler::doppler_pitch,
    occlusion::AudioOcclusion,
    panning::{compute_pan_angle, constant_power_pan},
};
pub use spatial_params::{PreparedSpatialParams, SpatialParams};

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;

pub use geometry::GeometryOcclusionOptionsInternal;
pub use schema::DiffractionInternal;
pub use spatial::attenuation::AttenuationModelInternal;
pub use spatial::listeners::ListenerSelectionInternal;
pub use spatial::occlusion::RecordedOcclusionFilterInternal;
pub use spatial::paths::{VoicePathInternal, VoicePathsInternal};
pub use spatial::renderers::PreparedSpatializersInternal;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub use spatial::rooms::RoomPortalInfo;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub use spatial::rooms::emitters::RoomGraphInternal;

#[cfg(test)]
#[path = "tests/reverb_sends.rs"]
mod reverb_send_tests;
