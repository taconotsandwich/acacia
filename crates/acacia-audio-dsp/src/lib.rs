//! Internal building block of `acacia-audio`; not a stable API.
//! Games use the `acacia-audio` facade.

pub mod cost;
pub mod dsp;
pub mod geometry;
pub mod processor;
pub mod reverb_zone;
pub mod schema;
pub mod spatial;
pub mod stream;
pub mod time_pitch;

mod curve;
mod spatial_params;

pub use acacia_audio_core::{
    AmbisonicFormat, AudioClip, AudioClipData, AudioClipLoadType, AudioClipMetadata, AudioCodec,
    AudioCue, AudioError, AudioMemory, AudioMemoryCategory, AudioMemoryUsage, AudioSampleLoop,
    AudioSampleMemory, BusId, ChannelMixMatrix, GraphError, MAX_AUDIO_CHANNELS, PreparedMixMatrix,
    PreparedResampleHistory, Speaker, SpeakerLayout, VcaId, VoiceId, Waveform,
};
pub use cost::CpuCost;
pub use curve::CurveShape;
pub use dsp::{
    DspEffect, DspEffectConfig, DspEffectKind, DspParam, DspParamKind, DspSidechain,
    DspSnapshotError, DspValue, PreparedDspValue,
};
pub use geometry::{
    GeometryDimension, GeometryOcclusionOptions, GeometryOcclusionState, GeometryOcclusionStatus,
};
pub use reverb_zone::{
    MAX_REVERB_BUSES, MAX_REVERB_ZONES, PreparedReverbZones, ReverbZone, ReverbZoneBounds,
    ReverbZoneId,
};
pub use schema::{
    AudioDiffractionSettings, AudioPortal, AudioReflectSettings, AudioRoom, AudioSurface,
    AudioSurfaceMaterial, MultiPositionEmitter, MultiPositionMode,
};
pub use spatial::PreparedAttenuation;
#[cfg(feature = "hrtf")]
pub use spatial::hrtf::{HrtfDataset, HrtfMeasurement, MeasuredHrtf};
pub use spatial::hrtf::{HrtfSpatializer, PanningSpatializer, Spatializer};
pub use spatial::listeners::{
    AudioListener, ListenerBlend, ListenerSelection, ListenerSet, MAX_LISTENERS,
};
pub use spatial::renderers::PreparedSpatializers;
pub use spatial::{
    ListenerState,
    attenuation::{Attenuation, AttenuationModel},
    cone::DirectionalCone,
    doppler::doppler_pitch,
    occlusion::OcclusionParams,
    panning::{compute_pan_angle, constant_power_pan},
};
pub use spatial_params::{PreparedSpatialParams, SpatialParams};
pub use stream::decoder::AudioDecoder;

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;

#[cfg(feature = "ffi")]
pub mod ffi;

pub use dsp::config::parameters::DspEffectConfigInternal;
pub use dsp::parameter::prepared::PreparedDspValueInternal;
pub use dsp::sidechain::DspSidechainInternal;
pub use geometry::GeometryOcclusionOptionsInternal;
pub use processor::NativeDspFactoryInternal;
pub use processor::spatializer::NativeSpatializerFactoryInternal;
pub use reverb_zone::runtime::PreparedReverbZonesInternal;
pub use spatial::attenuation::AttenuationModelInternal;
pub use spatial::listeners::ListenerSelectionInternal;
pub use spatial::occlusion::RecordedOcclusionFilterInternal;
pub use spatial::paths::{VoicePathInternal, VoicePathsInternal};
pub use spatial::renderers::PreparedSpatializersInternal;
pub use stream::buffers::StreamBufferOptionsInternal;
pub use stream::source::StreamSourceInternal;

#[cfg(feature = "test-support")]
pub mod testing {
    pub const TIME_PITCH_WINDOW: usize = crate::time_pitch::WINDOW;
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub use spatial::rooms::emitters::RoomGraphInternal;
