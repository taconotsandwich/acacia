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
pub use acacia_audio_core::*;
pub use acacia_audio_dsp::*;
pub mod analysis;
pub mod backend;
pub mod clock;
pub mod command;
pub mod command_capture;
pub mod config;
pub mod dsp;
pub mod event;
pub mod midi;
pub mod mixer;
pub mod pcm;
pub mod preset;
pub mod processor;
pub mod schema;
pub mod source_graph;
pub mod spatial;
pub mod state;
pub mod stream;
pub mod transport;
pub mod voice;
pub use acacia_audio_core::error;
pub use acacia_audio_dsp::time_pitch;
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
pub use clock::{
    AutomationCurve, AutomationHandle, AutomationPoint, BeatClock, ClockAutomationTarget, DspClock,
    MusicalTime, Quantization, ScheduledTime,
};
pub use command::{AudioCommand, PreparedSpatialParams, SpatialParams, VoiceStart};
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
pub use config::SendTap;
pub use config::{AudioConfig, BusConfig};
#[cfg(feature = "wav")]
pub use mixer::capture::{AudioCaptureFormat, AudioCaptureOptions, AudioCaptureStatus};
pub use mixer::compensation::{
    CompensationPreparation, LatencyCompensationState, LatencyCompensationStatus,
};
pub use mixer::meter::BusMeterSnapshot;
pub use source_graph::{
    GraphComposition, GraphConnection, GraphError, GraphInterfacePin, GraphLayout, GraphMath,
    GraphNodeLayout, GraphOutput, GraphPin, GraphPreset, GraphReplacementState, GraphSignal,
    GraphValue, MAX_MODAL_MODES, ModalMaterial, ModalMode, ModalOptions, SourceGraph,
    SourceGraphDefinition, SourceGraphNode, SourceGraphNodeKind, SourceGraphOptions, WindOptions,
};
pub use voice::monitor::{PlaybackState, VoiceMarker, VoiceMonitor, VoiceStatus};
pub use voice::preset::{AudioPreset, EffectDefinition, EffectPreset};
pub use voice::routing::VoiceSend;
pub use voice::time_stretch::{TimeStretchOptions, TimeStretchQuality};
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

pub mod buffering;
pub use buffering::AudioStreamBuffering;
pub use schema::{
    AmbisonicOrder, AudioObjectConfig, HdrConfig, HdrReleaseMode, SecondaryOutputConfig, hdr,
    output,
};
pub use state::options::{Placement, PlayOptions};
mod output_mode;
pub use event::{
    ActiveSnapshot, AudioBusBindings, AudioEventId, AudioSnapshotLoader, Automation,
    AutomationTarget, BlendedMix, BuiltinParameter, BusVolumeMix, ConcurrencyDucking,
    ConcurrencyOptions, ConcurrencyRule, ConcurrencySettings, DuckingMode, EffectParamMix,
    MAX_CONCURRENCY_GROUPS, ParameterDefinition, ParameterFlags, ParameterKind, SnapshotData,
    TransitionLatePolicy, VirtualBehavior, VirtualSettings, VirtualSettingsInternal, automation,
    blend, bus_bindings, bus_meters, concurrency, ducking, labeled_parameter, parameter,
    transition_status, validate_group, validate_name, virtual_behavior,
};
#[cfg(feature = "test-support")]
pub use midi::articulation;
#[cfg(feature = "wav")]
#[cfg(feature = "test-support")]
pub use midi::dls;
pub use midi::{
    MAX_MIDI_MESSAGE_BYTES, MidiArticulation, MidiBankOptions, MidiDecoder, MidiDecoderStatus,
    MidiEnvelope, MidiFile, MidiFileDivision, MidiFileEvent, MidiFileEventKind, MidiFileFormat,
    MidiFileOptions, MidiFileTimedEvent, MidiFileTimeline, MidiFileTrack, MidiFrameRate,
    MidiInstrument, MidiKeyRange, MidiMessage, MidiQueueOptions, MidiRegion, MidiSampleBank,
    MidiSampleBankInternal, MidiSampleLoop, MidiSampleOptions, MidiSamplerMonitor,
    MidiSamplerOptions, MidiSamplerStatus, bank, decoder, file, message, sampler, storage_bytes,
};
pub use output_mode::AudioOutputMode;
pub use processor::{
    AudioPlugin, AudioPluginId, AudioProcessor, AudioProcessorId, AudioProcessorKind,
    AudioProcessorRegistry, AudioProcessors,
};
pub mod ports;

pub use backend::{AudioBackend, AudioBackendInfo};
pub use mixer::{AudioDiagnosticsSnapshot, BusCpuCost, CpuCost, RenderLimits};
mod effect_handle;
pub mod input;
pub mod session;
pub use acacia_audio_dsp::stream::buffers::{StreamBufferOptions, StreamBufferStatus};
pub use effect_handle::{EffectHandle, EffectTarget};
pub use input::{AudioPcmRead, AudioTimestampSource};
#[cfg(feature = "wav")]
pub use pcm::file_recording;
pub use pcm::{
    AudioPcmFormat, AudioPcmOptions, AudioPcmStatus, AudioPcmSubscription, MAX_SUBSCRIPTIONS,
    Shared, Tap, push, subscribe, validate_format,
};

pub use event::transition_status::TransitionPhase;

pub use pcm::recording::{
    AudioRecordedClip, AudioRecording, AudioRecordingOptions, AudioRecordingStatus,
};
pub mod channels;
pub use channels::soundfield::{AmbisonicOptions, AmbisonicSpace, PreparedAmbisonic};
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

pub use event::bus_meters::{AudioBusMeter, AudioBusMeterInspection};

pub use acacia_audio_core::validation::invalid;
#[cfg(feature = "test-support")]
pub use acacia_audio_dsp::testing;
pub use event::snapshot;
pub use pcm::recording;

#[cfg(all(test, feature = "wav"))]
#[path = "tests/support/wait.rs"]
mod wait;
