use crate::SourceGraphDefinition;
use crate::{AutomationPoint, VoiceId};
use acacia_audio_core::SpeakerLayout;
pub use acacia_audio_mixer::command_capture::AnalyzerRecording;
pub use acacia_audio_mixer::command_capture::AudioCheckpointStatus;
pub use acacia_audio_mixer::command_capture::AudioCommandApplication;
pub use acacia_audio_mixer::command_capture::AudioCommandCaptureOptions;
pub use acacia_audio_mixer::command_capture::AudioCommandCaptureStatus;
pub use acacia_audio_mixer::command_capture::AudioCommandDisposition;
pub use acacia_audio_mixer::command_capture::AudioRecordedRenderBlock;
pub use acacia_audio_mixer::command_capture::CapturedCommand;
pub use acacia_audio_mixer::command_capture::GraphInputApplication;
pub use acacia_audio_mixer::command_capture::GraphInputDisposition;
pub use acacia_audio_mixer::command_capture::RecordedAnalyzer;
pub use acacia_audio_mixer::command_capture::RecordedAnalyzerBlock;
pub use acacia_audio_mixer::command_capture::RecordedAnalyzerCommand;
pub use acacia_audio_mixer::command_capture::RecordedAnalyzerDefinition;
pub use acacia_audio_mixer::command_capture::RecordedAnalyzerEvent;
pub use acacia_audio_mixer::command_capture::RecordedAnalyzerObservation;
pub use acacia_audio_mixer::command_capture::RecordedBus;
pub use acacia_audio_mixer::command_capture::RecordedBusGraph;
pub use acacia_audio_mixer::command_capture::RecordedClipWrite;
pub use acacia_audio_mixer::command_capture::RecordedDeadline;
pub use acacia_audio_mixer::command_capture::RecordedDeadlineUpdate;
pub use acacia_audio_mixer::command_capture::RecordedDecision;
pub use acacia_audio_mixer::command_capture::RecordedEffect;
pub use acacia_audio_mixer::command_capture::RecordedEffectChain;
pub use acacia_audio_mixer::command_capture::RecordedEffectParameter;
pub use acacia_audio_mixer::command_capture::RecordedFade;
pub use acacia_audio_mixer::command_capture::RecordedFileWrite;
pub use acacia_audio_mixer::command_capture::RecordedGraphAsset;
pub use acacia_audio_mixer::command_capture::RecordedGraphClip;
pub use acacia_audio_mixer::command_capture::RecordedGraphClipSource;
pub use acacia_audio_mixer::command_capture::RecordedGraphInput;
pub use acacia_audio_mixer::command_capture::RecordedGroupCheckpoint;
pub use acacia_audio_mixer::command_capture::RecordedGroupGate;
pub use acacia_audio_mixer::command_capture::RecordedMidiSampler;
pub use acacia_audio_mixer::command_capture::RecordedMixerCommand;
pub use acacia_audio_mixer::command_capture::RecordedModulator;
pub use acacia_audio_mixer::command_capture::RecordedOcclusionFilter;
pub use acacia_audio_mixer::command_capture::RecordedPendingSeek;
pub use acacia_audio_mixer::command_capture::RecordedPendingStop;
pub use acacia_audio_mixer::command_capture::RecordedPreparedCommand;
pub use acacia_audio_mixer::command_capture::RecordedReverbSends;
pub use acacia_audio_mixer::command_capture::RecordedReverbZones;
pub use acacia_audio_mixer::command_capture::RecordedScheduledTime;
pub use acacia_audio_mixer::command_capture::RecordedSidechainHistory;
pub use acacia_audio_mixer::command_capture::RecordedSnapshotLayer;
pub use acacia_audio_mixer::command_capture::RecordedSnapshotMix;
pub use acacia_audio_mixer::command_capture::RecordedSnapshotRamp;
pub use acacia_audio_mixer::command_capture::RecordedSpatialListener;
pub use acacia_audio_mixer::command_capture::RecordedSpatialVoice;
pub use acacia_audio_mixer::command_capture::RecordedSpatializers;
pub use acacia_audio_mixer::command_capture::RecordedStream;
pub use acacia_audio_mixer::command_capture::RecordedStreamEvent;
pub use acacia_audio_mixer::command_capture::RecordedStreamObservation;
pub use acacia_audio_mixer::command_capture::RecordedStreamReadStatus;
pub use acacia_audio_mixer::command_capture::RecordedStreamReplacement;
pub use acacia_audio_mixer::command_capture::RecordedStreamRoute;
pub use acacia_audio_mixer::command_capture::RecordedTimeStretch;
pub use acacia_audio_mixer::command_capture::RecordedTimedCommand;
pub use acacia_audio_mixer::command_capture::RecordedTransitionBridge;
pub use acacia_audio_mixer::command_capture::RecordedTransitionBridgeState;
pub use acacia_audio_mixer::command_capture::RecordedTransitionCheckpoint;
pub use acacia_audio_mixer::command_capture::RecordedTransitionProgress;
pub use acacia_audio_mixer::command_capture::RecordedVca;
pub use acacia_audio_mixer::command_capture::RecordedVoiceStart;
pub use acacia_audio_mixer::command_capture::RecordedVoiceTransport;
use acacia_audio_mixer::mixer::state::RecordedReflections;
use std::collections::BTreeMap;

pub type AudioCommandRecord =
    acacia_audio_mixer::command_capture::AudioCommandRecord<crate::SourceGraphDefinition>;

pub type AudioCommandCaptureLog =
    acacia_audio_mixer::command_capture::AudioCommandCaptureLog<crate::SourceGraphDefinition>;

pub type RecordedAudioCommand =
    acacia_audio_mixer::command_capture::RecordedAudioCommand<crate::SourceGraphDefinition>;

pub type RecordedGraph<
    D = SourceGraphDefinition,
    C = BTreeMap<String, RecordedGraphClip>,
    N = Vec<(u32, RecordedGraphClipSource)>,
    S = Vec<u8>,
> = acacia_audio_mixer::command_capture::RecordedGraph<D, C, N, S>;

pub type RecordedGraphReplacement<G = RecordedGraph> =
    acacia_audio_mixer::command_capture::RecordedGraphReplacement<G>;

pub type RecordedGraphReplacementState<G = Box<RecordedGraph>> =
    acacia_audio_mixer::command_capture::RecordedGraphReplacementState<G>;

pub type RecordedVoiceGroup<V = Vec<RecordedPlayback>> =
    acacia_audio_mixer::command_capture::RecordedVoiceGroup<V>;

pub type RecordedPlayback =
    acacia_audio_mixer::command_capture::RecordedPlayback<crate::SourceGraphDefinition>;

pub type RecordedSource =
    acacia_audio_mixer::command_capture::RecordedSource<crate::SourceGraphDefinition>;

pub type RecordedTransition<V = Vec<RecordedPreparedVoice>, O = Vec<VoiceId>> =
    acacia_audio_mixer::command_capture::RecordedTransition<V, O>;

pub type RecordedPreparedVoice<
    P = RecordedPlayback,
    A = Vec<AutomationPoint>,
    H = Vec<u32>,
    D = RecordedAnalyzer,
    S = Vec<u8>,
    M = Box<crate::RecordedMidiSampler>,
> = acacia_audio_mixer::command_capture::RecordedPreparedVoice<P, A, H, D, S, M>;

pub type RecordedMixerVoice<P = RecordedPreparedVoice> =
    acacia_audio_mixer::command_capture::RecordedMixerVoice<P>;

pub type RecordedMixerState<
    G = RecordedBusGraph,
    V = Vec<Option<RecordedMixerVoice>>,
    S = Vec<Option<RecordedSpatialVoice>>,
    R = RecordedReverbZones,
    L = SpeakerLayout,
    C = Vec<u8>,
    Q = Vec<crate::RecordedGroupCheckpoint>,
    T = Vec<Option<crate::RecordedTransition>>,
    X = Option<RecordedReflections>,
> = acacia_audio_mixer::command_capture::RecordedMixerState<G, V, S, R, L, C, Q, T, X>;

mod control;
pub use control::{AudioCommandCapture, AudioCommandReplay};
