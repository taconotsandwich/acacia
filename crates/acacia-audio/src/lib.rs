#![cfg_attr(
    all(
        target_arch = "wasm32",
        feature = "web-worklet",
        target_feature = "atomics"
    ),
    feature(stdarch_wasm_atomic_wait)
)]

pub mod analysis;
mod backend;
pub use backend::{AudioBackend, AudioBackendInfo};
mod buffering;
pub use buffering::AudioStreamBuffering;
mod bank;
mod memory;
pub use bank::{
    AudioBankAsset, AudioBankAssetKind, AudioBankId, AudioBankInfo, AudioBankLease,
    AudioBankLoadOptions, AudioBanks, AudioSampleMemory, MAX_AUDIO_BANK_ASSETS, MAX_AUDIO_BANKS,
};
pub use memory::{AudioMemory, AudioMemoryCategory, AudioMemoryUsage};
#[cfg(all(target_os = "android", not(test)))]
mod android;
#[cfg(target_os = "ios")]
mod apple_io;
pub mod channels;
pub mod clip;
pub mod clock;
pub mod command;
pub mod components;
pub mod config;
mod device_config;
#[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
mod device_pcm;
pub mod devices;
pub mod dsp;
pub mod error;
pub mod event;
mod geometry;
mod reverb_zone;
pub mod schema;
pub use geometry::{
    GeometryDimension, GeometryOcclusionOptions, GeometryOcclusionState, GeometryOcclusionStatus,
};
pub use reverb_zone::{
    MAX_REVERB_BUSES, MAX_REVERB_ZONES, PreparedReverbZones, ReverbZone, ReverbZoneBounds,
    ReverbZoneId,
};
pub use schema::*;
#[cfg(feature = "ffi")]
pub mod ffi;
pub mod input;
pub mod inspection;
pub use inspection::*;
pub mod live_update;
pub use live_update::*;
pub mod command_capture;
pub use command_capture::{
    AudioCheckpointStatus, RecordedMixerState, RecordedMixerVoice, RecordedOcclusionFilter,
    RecordedSpatialListener, RecordedSpatialVoice,
};
pub use command_capture::{
    AudioCommandApplication, AudioCommandCapture, AudioCommandCaptureLog,
    AudioCommandCaptureOptions, AudioCommandCaptureStatus, AudioCommandDisposition,
    AudioCommandRecord, AudioCommandReplay, AudioRecordedRenderBlock, RecordedAudioCommand,
    RecordedDeadline, RecordedDeadlineUpdate, RecordedEffect, RecordedEffectChain,
    RecordedEffectParameter, RecordedPlayback, RecordedPreparedCommand, RecordedScheduledTime,
    RecordedSnapshotLayer, RecordedSnapshotMix, RecordedSnapshotRamp, RecordedSource,
    RecordedSpatializers, RecordedTimeStretch, RecordedTimedCommand, RecordedVoiceStart,
};
pub use command_capture::{
    GraphInputApplication, GraphInputDisposition, RecordedGraph, RecordedGraphAsset,
    RecordedGraphClip, RecordedGraphClipSource, RecordedGraphInput, RecordedGraphReplacement,
    RecordedGraphReplacementState, RecordedGroupCheckpoint,
};
pub use command_capture::{
    RecordedAnalyzer, RecordedAnalyzerBlock, RecordedAnalyzerCommand, RecordedAnalyzerDefinition,
    RecordedAnalyzerEvent, RecordedAnalyzerObservation, RecordedClipWrite, RecordedFileWrite,
};
pub use command_capture::{
    RecordedBus, RecordedBusGraph, RecordedMixerCommand, RecordedModulator, RecordedReverbZones,
    RecordedSidechainHistory, RecordedVca,
};
pub use command_capture::{
    RecordedDecision, RecordedFade, RecordedPendingSeek, RecordedPendingStop,
    RecordedPreparedVoice, RecordedReverbSends, RecordedStreamRoute, RecordedTransition,
    RecordedTransitionBridge, RecordedTransitionBridgeState, RecordedTransitionCheckpoint,
    RecordedTransitionProgress, RecordedVoiceTransport,
};
pub use command_capture::{RecordedGroupGate, RecordedMidiSampler, RecordedVoiceGroup};
pub use command_capture::{
    RecordedStream, RecordedStreamEvent, RecordedStreamObservation, RecordedStreamReadStatus,
    RecordedStreamReplacement,
};
pub mod midi;
pub mod mixer;
pub use midi::{
    MAX_MIDI_MESSAGE_BYTES, MidiAccessState, MidiAccessStatus, MidiArticulation, MidiBankOptions,
    MidiDecoder, MidiDecoderStatus, MidiDevices, MidiDirection, MidiDispatch, MidiEnvelope,
    MidiFile, MidiFileDispatch, MidiFileDivision, MidiFileEvent, MidiFileEventKind, MidiFileFormat,
    MidiFileOptions, MidiFilePlayback, MidiFilePlaybackStatus, MidiFileTimedEvent,
    MidiFileTimeline, MidiFileTrack, MidiFrameRate, MidiInput, MidiInputEvent, MidiInputEventInfo,
    MidiInputOptions, MidiInputStatus, MidiInstrument, MidiKeyRange, MidiMessage, MidiOutput,
    MidiOutputStatus, MidiPortInfo, MidiQueueOptions, MidiQueueStatus, MidiRegion, MidiSampleBank,
    MidiSampleLoop, MidiSampleOptions, MidiSamplerMonitor, MidiSamplerOptions, MidiSamplerStatus,
    MidiScheduleId, MidiScheduler,
};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub mod node_descriptors;
pub mod output;
mod pcm;
pub mod plugin;
mod preset;
pub mod processor;
mod resample;
mod session;
pub mod source_graph;
pub mod spatial;
pub mod state;
pub use voice::time_stretch::{TimeStretchOptions, TimeStretchQuality};
pub mod stream;
mod time_pitch;
mod transport;
pub mod voice;

use serde::{Deserialize, Serialize};
use std::fmt;

/// The target rustflags an AudioWorklet build for the Web adds: atomics and
/// one imported, shared memory that the page and the worklet both use.
pub const WEB_WORKLET_RUSTFLAG: &str = "-C target-feature=+atomics,+bulk-memory,+mutable-globals -C link-arg=--shared-memory -C link-arg=--import-memory -C link-arg=--max-memory=2147483648 -C link-arg=--export=__wasm_init_tls -C link-arg=--export=__tls_size -C link-arg=--export=__tls_align -C link-arg=--export=__tls_base";

#[cfg(test)]
#[path = "tests/test_allocation/mod.rs"]
mod test_allocation;

#[cfg(test)]
#[path = "tests/timing.rs"]
mod test_timing;

#[cfg(test)]
#[path = "tests/support/typed_effect.rs"]
mod test_effect;

#[cfg(all(
    test,
    not(target_arch = "wasm32"),
    feature = "opus",
    feature = "flac",
    feature = "wav"
))]
#[path = "tests/codec_reference.rs"]
mod codec_reference;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct VoiceId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BusId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct VcaId(pub u32);

impl fmt::Display for VoiceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "VoiceId({})", self.0)
    }
}

impl fmt::Display for BusId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "BusId({})", self.0)
    }
}

pub use analysis::{
    AudioClipAnalysis, AudioClipAnalysisOptions, AudioClipAnalysisProgress, AudioClipAnalysisState,
};
#[cfg(feature = "analysis")]
pub use analysis::{
    ConstantQOptions, ConstantQSnapshot, SpectrumOptions, SpectrumSnapshot, SpectrumWindow,
};
pub use analysis::{EnvelopeMode, EnvelopeOptions, EnvelopeSnapshot};
pub use analysis::{LoudnessHistogram, LoudnessSnapshot};
#[cfg(feature = "analysis")]
pub use analysis::{OnsetEvent, OnsetOptions, OnsetSnapshot};
pub use channels::soundfield::{AmbisonicOptions, AmbisonicSpace, PreparedAmbisonic};
pub use channels::{
    AmbisonicFormat, ChannelMixMatrix, MAX_AUDIO_CHANNELS, PreparedMixMatrix, Speaker,
    SpeakerLayout,
};
pub use clip::{
    AudioClip, AudioClipData, AudioClipLoadType, AudioClipMetadata, AudioCodec, AudioCue,
    AudioSampleLoop, Waveform,
};
pub use clock::{
    AutomationCurve, AutomationHandle, AutomationPoint, BeatClock, ClockAutomationTarget, DspClock,
    MusicalTime, Quantization, ScheduledTime,
};
pub use command::{AudioCommand, PreparedSpatialParams, SpatialParams, VoiceStart};
pub use components::{
    AudioListener2D, AudioListener3D, AudioSource2D, AudioSource3D, AudioSourceComponent,
    AudioSourceSettings,
};
pub use config::SendTap;
pub use config::{AudioConfig, BusConfig};
pub use devices::{
    AudioDefaultDeviceChange, AudioDeviceInfo, AudioDeviceKind, AudioDeviceListChange,
    AudioDeviceUpdate, AudioDevices,
};
pub use dsp::{
    DspEffect, DspEffectConfig, DspEffectKind, DspParam, DspParamKind, DspSidechain,
    DspSnapshotError, DspValue, PreparedDspValue,
};
pub use error::AudioError;
pub use event::AudioStateGroupInspection;
pub use event::{
    ActiveSnapshot, AudioEventDefinition, AudioEventId, AudioEvents, AudioNotice, Automation,
    AutomationTarget, BlendedMix, BuiltinParameter, BusVolumeMix, ConcurrencyDecision,
    ConcurrencyDecisionKind, ConcurrencyDiagnostics, ConcurrencyDucking, ConcurrencyOptions,
    ConcurrencyPlayback, ConcurrencyReason, ConcurrencyRule, ConcurrencyScope, ConcurrencySettings,
    DuckingMode, EffectParamMix, EventCommand, EventInstance, EventLayer, EventState,
    EventTransition, Instrument, Marker, ParameterDefinition, ParameterFlags, ParameterKind,
    Region, SelectionMode, SnapshotData, StealingMode, Timeline, TimelineAction,
    TransitionCondition, TransitionDestination, TransitionLatePolicy, TransitionPhase,
    TransitionStatus, blend,
};
pub use event::{AudioBusBindingInspection, AudioBusBindings};
pub use event::{AudioBusMeter, AudioBusMeterInspection};
pub use event::{
    AudioOwnerId, AudioOwnerInspection, AudioOwnerParameterInspection, DEFAULT_AUDIO_OWNER_BUDGET,
};
#[cfg(all(not(test), target_os = "android"))]
pub use input::set_android_activity;
pub use input::{
    AudioInput, AudioInputDiagnostics, AudioInputDriftOptions, AudioInputDriftStatus,
    AudioInputFormat, AudioInputInspection, AudioInputMonitorOptions, AudioInputOptions,
    AudioInputPermission, AudioInputPosition, AudioInputProcessingCapabilities,
    AudioInputProcessingMode, AudioInputProcessingOptions, AudioInputProcessingState,
    AudioInputProcessingStatus, AudioInputSession, AudioInputSessionId,
    AudioInputSessionInspection, AudioPcmRead, AudioTimestampSource,
};
#[cfg(test)]
use mixer::MixerEngine;
#[cfg(feature = "wav")]
pub use mixer::capture::{AudioCaptureFormat, AudioCaptureOptions, AudioCaptureStatus};
pub use mixer::compensation::{
    CompensationPreparation, LatencyCompensationState, LatencyCompensationStatus,
};
pub use mixer::control::Sidechain;
pub use mixer::control::{BusInfo, EffectHandle, EffectTarget, VcaInfo};
pub use mixer::meter::BusMeterSnapshot;
pub use mixer::{AudioDiagnosticsSnapshot, AudioMixer, BusCpuCost, CpuCost, RenderLimits};
#[cfg(feature = "dimension-2d")]
pub use node_descriptors::{
    register_audio_listener2d_descriptor, register_audio_source2d_descriptor,
};
#[cfg(feature = "dimension-3d")]
pub use node_descriptors::{
    register_audio_listener3d_descriptor, register_audio_source3d_descriptor,
};
pub use output::{
    AUDIO_OUTPUT_PROBE_SAMPLE_RATE, AudioOutputFormat, AudioOutputMode, AudioOutputStream,
    audio_has_error, probe_default_audio_output_device,
};
#[cfg(feature = "wav")]
pub use pcm::file_recording::{
    AudioFileRecording, AudioFileRecordingEvent, AudioFileRecordingOptions,
    AudioFileRecordingStatus,
};
pub use pcm::push::{AudioPcmStream, AudioPcmStreamOptions, AudioPcmStreamStatus};
pub use pcm::recording::{
    AudioRecordedClip, AudioRecording, AudioRecordingOptions, AudioRecordingStatus,
};
pub use pcm::{AudioPcmFormat, AudioPcmOptions, AudioPcmStatus, AudioPcmSubscription};
pub use plugin::{
    AudioPlugin, refresh_audio_mixer_state, stop_active_audio_voices, switch_audio_output_device,
    switch_audio_output_mode,
};
pub use resample::PreparedResampleHistory;
pub use session::{
    AudioSessionChange, AudioSessionReason, AudioSessionRecovery, AudioSessionState,
};
pub use source_graph::{
    AudioPlayable, GraphComposition, GraphConnection, GraphError, GraphInterfacePin, GraphLayout,
    GraphMath, GraphNodeLayout, GraphOutput, GraphPin, GraphPreset, GraphReplacementState,
    GraphSignal, GraphValue, MAX_MODAL_MODES, ModalMaterial, ModalMode, ModalOptions, SourceGraph,
    SourceGraphDefinition, SourceGraphNode, SourceGraphNodeKind, SourceGraphOptions, WindOptions,
};
pub use spatial::PreparedAttenuation;
pub use spatial::listeners::{
    AudioListener, ListenerBlend, ListenerSelection, ListenerSet, MAX_LISTENERS,
};
pub use spatial::renderers::PreparedSpatializers;
pub use spatial::{
    ListenerState,
    attenuation::{Attenuation, AttenuationModel},
    doppler::doppler_pitch,
    panning::{compute_pan_angle, constant_power_pan},
};
pub use state::output::HapticMotors;
pub use state::{
    AudioClock, AudioSourceDomain, AudioSourceKey, AudioSourceTracking, AudioState, Placement,
    PlayOptions,
};
pub use stream::buffers::{StreamBufferOptions, StreamBufferStatus};
pub use stream::decoder::AudioDecoder;
pub use voice::{
    fade::{Fade, FadeShape},
    granular::{GrainEnvelope, GranularMonitor, GranularOptions, GranularStatus},
    modulation::{
        LfoWaveform, MAX_MODULATORS, ModulationCombination, ModulationTarget, Modulator,
        ModulatorAction, ModulatorHandle, ModulatorOwner, ModulatorSource,
    },
    oscillator::OscillatorOptions,
    pool::VoicePool,
    scoring::VirtualVoice,
    source::{VoiceSource, VoiceState},
    stream::{
        STREAMING_VOICE_LATENCY_MS, StreamingVoiceConsumer, StreamingVoiceCursor,
        StreamingVoiceMonitor, StreamingVoiceProducer, streaming_voice,
        streaming_voice_with_latency,
    },
};

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;

#[cfg(feature = "hrtf")]
pub use spatial::hrtf::{HrtfDataset, HrtfMeasurement, MeasuredHrtf};
pub use spatial::hrtf::{HrtfSpatializer, PanningSpatializer};
pub use spatial::{cone::DirectionalCone, hrtf::Spatializer, occlusion::OcclusionParams};
pub use voice::monitor::{PlaybackState, VoiceMarker, VoiceMonitor, VoiceStatus};

#[cfg(test)]
use voice::fade::FadeState;

#[cfg(test)]
#[path = "tests/integration/mod.rs"]
mod integration;

#[cfg(feature = "test-support")]
pub mod testing {
    pub use crate::mixer::state::MixerEngine;
}

pub use voice::routing::VoiceSend;

pub use voice::preset::{AudioPreset, EffectDefinition, EffectPreset};
