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

#[cfg(all(test, feature = "ffi"))]
extern crate self as acacia_audio_event;

pub mod analysis;
pub use acacia_audio_mixer::backend::{AudioBackend, AudioBackendInfo};
pub use acacia_audio_mixer::buffering::AudioStreamBuffering;
mod bank;
pub use acacia_audio_core::{AudioMemory, AudioMemoryCategory, AudioMemoryUsage};
pub use bank::{
    AudioBankAsset, AudioBankAssetKind, AudioBankId, AudioBankInfo, AudioBankLease,
    AudioBankLoadOptions, AudioBanks, AudioSampleMemory, MAX_AUDIO_BANK_ASSETS, MAX_AUDIO_BANKS,
};
pub mod channels;
pub use acacia_audio_core::clip;
pub mod clock;
pub mod config;
pub mod dsp;
pub mod event;
pub mod schema;
pub use acacia_audio_dsp::geometry::{
    GeometryDimension, GeometryOcclusionOptions, GeometryOcclusionState, GeometryOcclusionStatus,
};
pub use acacia_audio_dsp::reverb_zone::{
    MAX_REVERB_BUSES, MAX_REVERB_ZONES, PreparedReverbZones, ReverbZone, ReverbZoneBounds,
    ReverbZoneId,
};
pub use schema::{
    AmbisonicOrder, AudioConversionProfile, AudioConversionProfileLoader, AudioConversionSettings,
    AudioConversionTarget, AudioDiffractionSettings, AudioLanguageVariant, AudioLanguageVariants,
    AudioLanguageVariantsLoader, AudioObjectConfig, AudioPortal, AudioReflectSettings,
    AudioReflectSettingsLoader, AudioRoom, AudioStateEntry, AudioStateGroup, AudioStateGroupLoader,
    AudioStateTransition, AudioSurface, AudioSurfaceMaterial, AudioSurfaceMaterialLoader,
    CONVERSION_TARGETS, ChildOptions, CurveShape, DIALOGUE_WILDCARD, DialogueEntry, DialogueEvent,
    HdrConfig, HdrReleaseMode, LayerCrossfade, MidiSamplerDocument, MidiSamplerDocumentLoader,
    MultiPositionEmitter, MultiPositionMode, MusicPlaylist, MusicRuleMatch, MusicSwitchContainer,
    MusicSync, MusicTransitionRule, PlaylistItem, SecondaryOutputConfig, SegmentCues, SequenceMode,
    SequenceSettings, Stinger, StingerTable, SwitchCase, SwitchContainer, TimelineTempo,
    VirtualBehavior, VirtualSettings,
};
#[cfg(feature = "ffi")]
pub mod ffi;
pub mod input;
pub mod inspection;
pub use inspection::{
    AudioBankAssetInspection, AudioBeatInspection, AudioBuiltinParameterInspection,
    AudioBusInspection, AudioEffectInspection, AudioEffectParameterInspection,
    AudioEventInspection, AudioEventParameterInspection, AudioEventsInspection, AudioInspection,
    AudioListenerInspection, AudioObjectInspection, AudioPluginInspection,
    AudioProcessorInspection, AudioProcessorsInspection, AudioVcaInspection, AudioVoiceInspection,
    BusAnalysisInspection, BusHdrInspection, DeliveryInspection, HapticBusInspection,
    LoudnessInspection, MAX_AUDIO_INSPECTION_BYTES, MAX_SPECTRUM_BANDS, MixInspection,
    OutputInspection, ReflectInspection, SecondaryOutputInspection, SpectrumInspection,
    SyncInspection, VoiceContributionInspection, VoicePathInspection,
};
pub mod live_update;
pub use live_update::{
    AudioLiveCaptureHost, AudioLiveCommand, AudioLiveContext, AudioLiveEdit, AudioLiveEditResult,
    AudioLiveErrorCode, AudioLiveOutcome, AudioLiveRequest, AudioLiveResponse, AudioLiveSession,
    MAX_AUDIO_LIVE_REQUEST_BYTES,
};
#[cfg(not(target_arch = "wasm32"))]
pub use live_update::{AudioLiveUpdate, AudioLiveUpdateOptions, AudioLiveUpdateStatus};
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
pub mod output;
mod pcm;
pub mod plugin;
mod preset;
pub mod processor;
mod session;
pub mod source_graph;
pub mod spatial;
pub mod state;
pub use voice::time_stretch::{TimeStretchOptions, TimeStretchQuality};
pub mod stream;
#[cfg(test)]
#[path = "tests/time_pitch_integration.rs"]
pub(crate) mod time_pitch_integration_tests;
pub mod voice;
pub use acacia_audio_device::WEB_WORKLET_RUSTFLAG;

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
#[doc(hidden)]
#[path = "workloads/codec_seek.rs"]
pub mod codec_seek_workload;

pub use acacia_audio_core::{BusId, VcaId, VoiceId};

pub use acacia_audio_core::AudioError;
pub use acacia_audio_core::PreparedResampleHistory;
pub use acacia_audio_device::{
    AudioDefaultDeviceChange, AudioDeviceInfo, AudioDeviceKind, AudioDeviceListChange,
    AudioDeviceUpdate, AudioDevices,
};
pub use acacia_audio_device::{
    AudioListener2D, AudioListener3D, AudioSource2D, AudioSource3D, AudioSourceComponent,
    AudioSourceSettings,
};
#[cfg(feature = "dimension-2d")]
pub use acacia_audio_device::{
    register_audio_listener2d_descriptor, register_audio_source2d_descriptor,
};
#[cfg(feature = "dimension-3d")]
pub use acacia_audio_device::{
    register_audio_listener3d_descriptor, register_audio_source3d_descriptor,
};
pub use acacia_audio_dsp::spatial::listeners::{
    AudioListener, ListenerBlend, ListenerSelection, ListenerSet, MAX_LISTENERS,
};
pub use acacia_audio_dsp::spatial::renderers::PreparedSpatializers;
pub use acacia_audio_dsp::spatial::{
    attenuation::{Attenuation, AttenuationModel},
    doppler::doppler_pitch,
    panning::{compute_pan_angle, constant_power_pan},
};
pub use acacia_audio_dsp::stream::decoder::AudioDecoder;
pub use acacia_audio_mixer::channels::soundfield::{
    AmbisonicOptions, AmbisonicSpace, PreparedAmbisonic,
};
pub use acacia_audio_mixer::command::{
    AudioCommand, PreparedSpatialParams, SpatialParams, VoiceStart,
};
pub use acacia_audio_mixer::mixer::meter::BusMeterSnapshot;
#[cfg(feature = "wav")]
pub use acacia_audio_mixer::pcm::file_recording::{
    AudioFileRecording, AudioFileRecordingEvent, AudioFileRecordingOptions,
    AudioFileRecordingStatus,
};
pub use acacia_audio_mixer::voice::{
    fade::{Fade, FadeShape},
    pool::VoicePool,
    scoring::VirtualVoice,
    source::{VoiceSource, VoiceState},
    stream::{
        STREAMING_VOICE_LATENCY_MS, StreamingVoiceConsumer, StreamingVoiceCursor,
        StreamingVoiceMonitor, StreamingVoiceProducer, streaming_voice,
        streaming_voice_with_latency,
    },
};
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
pub use config::SendTap;
pub use config::{AudioConfig, BusConfig};
pub use dsp::{
    DspEffect, DspEffectConfig, DspEffectKind, DspParam, DspParamKind, DspSidechain,
    DspSnapshotError, DspValue, PreparedDspValue,
};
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
pub use mixer::{AudioDiagnosticsSnapshot, AudioMixer, BusCpuCost, CpuCost, RenderLimits};
pub use output::{
    AUDIO_OUTPUT_PROBE_SAMPLE_RATE, AudioOutputFormat, AudioOutputMode, AudioOutputStream,
    audio_has_error, probe_default_audio_output_device,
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
pub use session::{
    AudioSessionChange, AudioSessionReason, AudioSessionRecovery, AudioSessionState,
};
pub use source_graph::{
    AudioPlayable, GraphComposition, GraphConnection, GraphError, GraphInterfacePin, GraphLayout,
    GraphMath, GraphNodeLayout, GraphOutput, GraphPin, GraphPreset, GraphReplacementState,
    GraphSignal, GraphValue, MAX_MODAL_MODES, ModalMaterial, ModalMode, ModalOptions, SourceGraph,
    SourceGraphDefinition, SourceGraphNode, SourceGraphNodeKind, SourceGraphOptions, WindOptions,
};
pub use spatial::ListenerState;
pub use spatial::PreparedAttenuation;
pub use state::output::HapticMotors;
pub use state::{
    AudioClock, AudioSourceDomain, AudioSourceKey, AudioSourceTracking, AudioState, Placement,
    PlayOptions,
};
pub use stream::buffers::{StreamBufferOptions, StreamBufferStatus};
pub use voice::{
    granular::{GrainEnvelope, GranularMonitor, GranularOptions, GranularStatus},
    modulation::{
        LfoWaveform, MAX_MODULATORS, ModulationCombination, ModulationTarget, Modulator,
        ModulatorAction, ModulatorHandle, ModulatorOwner, ModulatorSource,
    },
    oscillator::OscillatorOptions,
};

#[cfg(feature = "hrtf")]
pub use acacia_audio_dsp::spatial::hrtf::{HrtfDataset, HrtfMeasurement, MeasuredHrtf};
pub use acacia_audio_dsp::spatial::hrtf::{HrtfSpatializer, PanningSpatializer};
pub use acacia_audio_dsp::spatial::{
    cone::DirectionalCone, hrtf::Spatializer, occlusion::OcclusionParams,
};
pub use voice::monitor::{PlaybackState, VoiceMarker, VoiceMonitor, VoiceStatus};

#[cfg(test)]
use acacia_audio_mixer::voice::fade::state::FadeState;

#[cfg(test)]
#[path = "tests/integration/mod.rs"]
pub(crate) mod integration;

#[cfg(feature = "test-support")]
pub mod testing {
    pub use acacia_audio_mixer::mixer::state::MixerEngine;
}

pub use acacia_audio_mixer::voice::routing::VoiceSend;

pub use acacia_audio_mixer::voice::preset::{AudioPreset, EffectDefinition, EffectPreset};
#[cfg(all(test, feature = "dimension-3d"))]
#[path = "../../acacia-audio-dsp/src/tests/spatial/reflect_fixture.rs"]
mod test_reflection_support;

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
