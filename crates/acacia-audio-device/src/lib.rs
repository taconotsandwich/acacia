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

pub use acacia_audio_core::{AudioMemory, AudioMemoryCategory, AudioMemoryUsage};
pub use acacia_audio_mixer::backend::{AudioBackend, AudioBackendInfo};
pub use acacia_audio_mixer::buffering::AudioStreamBuffering;
pub use bank::{
    AudioBankAsset, AudioBankAssetKind, AudioBankId, AudioBankInfo, AudioBankLease,
    AudioBankLoadOptions, AudioBanks, AudioSampleMemory, MAX_AUDIO_BANK_ASSETS, MAX_AUDIO_BANKS,
};
pub mod channels;
pub use acacia_audio_core::clip;
pub mod clock;
pub mod components;
pub mod devices;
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
    VirtualBehavior, VirtualSettings, conversion, loaders, localization, midi_sampler, state_group,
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
pub mod plugin;
pub mod processor;
pub mod source_graph;
pub mod state;
pub use acacia_audio_mixer::voice::time_stretch::{TimeStretchOptions, TimeStretchQuality};
pub mod voice;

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

pub use acacia_audio_core::{BusId, VcaId, VoiceId};

pub use acacia_audio_core::AudioError;
pub use acacia_audio_core::PreparedResampleHistory;
pub use acacia_audio_dsp::dsp::{
    DspEffect, DspEffectConfig, DspEffectKind, DspParam, DspParamKind, DspSidechain,
    DspSnapshotError, DspValue, PreparedDspValue,
};
pub use acacia_audio_dsp::spatial::PreparedAttenuation;
pub use acacia_audio_dsp::spatial::listeners::{
    AudioListener, ListenerBlend, ListenerSelection, ListenerSet, MAX_LISTENERS,
};
pub use acacia_audio_dsp::spatial::renderers::PreparedSpatializers;
pub use acacia_audio_dsp::spatial::{
    ListenerState,
    attenuation::{Attenuation, AttenuationModel},
    doppler::doppler_pitch,
    panning::{compute_pan_angle, constant_power_pan},
};
pub use acacia_audio_dsp::stream::buffers::{StreamBufferOptions, StreamBufferStatus};
pub use acacia_audio_dsp::stream::decoder::AudioDecoder;
pub use acacia_audio_mixer::analysis::{
    AudioClipAnalysis, AudioClipAnalysisOptions, AudioClipAnalysisProgress, AudioClipAnalysisState,
};
#[cfg(feature = "analysis")]
pub use acacia_audio_mixer::analysis::{
    ConstantQOptions, ConstantQSnapshot, SpectrumOptions, SpectrumSnapshot, SpectrumWindow,
};
pub use acacia_audio_mixer::analysis::{EnvelopeMode, EnvelopeOptions, EnvelopeSnapshot};
pub use acacia_audio_mixer::analysis::{LoudnessHistogram, LoudnessSnapshot};
#[cfg(feature = "analysis")]
pub use acacia_audio_mixer::analysis::{OnsetEvent, OnsetOptions, OnsetSnapshot};
pub use acacia_audio_mixer::channels::soundfield::{
    AmbisonicOptions, AmbisonicSpace, PreparedAmbisonic,
};
pub use acacia_audio_mixer::command::{
    AudioCommand, PreparedSpatialParams, SpatialParams, VoiceStart,
};
pub use acacia_audio_mixer::config::SendTap;
pub use acacia_audio_mixer::config::{AudioConfig, BusConfig};
#[cfg(feature = "wav")]
pub use acacia_audio_mixer::mixer::capture::{
    AudioCaptureFormat, AudioCaptureOptions, AudioCaptureStatus,
};
pub use acacia_audio_mixer::mixer::compensation::{
    CompensationPreparation, LatencyCompensationState, LatencyCompensationStatus,
};
pub use acacia_audio_mixer::mixer::meter::BusMeterSnapshot;
#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;
pub use acacia_audio_mixer::voice::{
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
    AudioInput, AudioInputDiagnostics, AudioInputDriftOptions, AudioInputDriftStatus,
    AudioInputFormat, AudioInputInspection, AudioInputMonitorOptions, AudioInputOptions,
    AudioInputPermission, AudioInputPosition, AudioInputProcessingCapabilities,
    AudioInputProcessingMode, AudioInputProcessingOptions, AudioInputProcessingState,
    AudioInputProcessingStatus, AudioInputSession, AudioInputSessionId,
    AudioInputSessionInspection, AudioPcmRead, AudioTimestampSource,
};
pub use mixer::control::Sidechain;
pub use mixer::control::{BusInfo, EffectHandle, EffectTarget, VcaInfo};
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
pub use session::{
    AudioSessionChange, AudioSessionReason, AudioSessionRecovery, AudioSessionState,
};
pub use source_graph::{
    AudioPlayable, GraphComposition, GraphConnection, GraphError, GraphInterfacePin, GraphLayout,
    GraphMath, GraphNodeLayout, GraphOutput, GraphPin, GraphPreset, GraphReplacementState,
    GraphSignal, GraphValue, MAX_MODAL_MODES, ModalMaterial, ModalMode, ModalOptions, SourceGraph,
    SourceGraphDefinition, SourceGraphNode, SourceGraphNodeKind, SourceGraphOptions, WindOptions,
};
pub use state::output::HapticMotors;
pub use state::{
    AudioClock, AudioSourceDomain, AudioSourceKey, AudioSourceTracking, AudioState, Placement,
    PlayOptions,
};

#[cfg(feature = "hrtf")]
pub use acacia_audio_dsp::spatial::hrtf::{HrtfDataset, HrtfMeasurement, MeasuredHrtf};
pub use acacia_audio_dsp::spatial::hrtf::{HrtfSpatializer, PanningSpatializer};
pub use acacia_audio_dsp::spatial::{
    cone::DirectionalCone, hrtf::Spatializer, occlusion::OcclusionParams,
};
pub use acacia_audio_mixer::voice::monitor::{
    PlaybackState, VoiceMarker, VoiceMonitor, VoiceStatus,
};

#[cfg(any(test, feature = "test-support"))]
pub use mixer::control::custom_effect_workload;

#[cfg(feature = "test-support")]
pub mod testing {
    pub use acacia_audio_mixer::mixer::state::MixerEngine;

    /// Apply the production audio render worker's policy to this test thread.
    #[cfg(target_os = "macos")]
    pub fn configure_render_thread() -> Result<(), i32> {
        crate::output::configure_render_thread()
    }
}

pub use acacia_audio_mixer::voice::routing::VoiceSend;

pub use acacia_audio_mixer::voice::preset::{AudioPreset, EffectDefinition, EffectPreset};

#[cfg(test)]
#[path = "tests/reverb_zone_render.rs"]
pub(crate) mod reverb_zone_render_tests;

pub use event::{
    ActiveSnapshot, AudioEventDefinition, AudioEventId, AudioEventLoader, AudioNotice,
    AudioSnapshotLoader, Automation, AutomationTarget, BlendedMix, BuiltinParameter, BusVolumeMix,
    ConcurrencyDecision, ConcurrencyDecisionKind, ConcurrencyDiagnostics, ConcurrencyDucking,
    ConcurrencyOptions, ConcurrencyPlayback, ConcurrencyReason, ConcurrencyRule, ConcurrencyScope,
    ConcurrencySettings, DuckingMode, EffectParamMix, EventCommand, EventLayer, EventTransition,
    Instrument, MASTER_BUS, MAX_EVENT_NESTING, Marker, ParameterDefinition, ParameterFlags,
    ParameterKind, Region, SelectionMode, SnapshotData, StealingMode, Timeline, TimelineAction,
    TransitionCondition, TransitionDestination, TransitionLatePolicy, TransitionPhase,
    TransitionStatus, automation, blend, child_options, command, concurrency, definition, dialogue,
    ducking, instrument, layer_crossfade, music_switch, notices, parameter, parameter_value,
    playlist, reference, selection, sequence, stinger, switch, tempo, time_stretch, timeline,
    transition,
};

pub use acacia_audio_mixer::BusHdrInspection;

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
