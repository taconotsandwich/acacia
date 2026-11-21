pub use acacia_audio_device::command_capture::AnalyzerRecording;
pub use acacia_audio_device::command_capture::AudioCheckpointStatus;
pub use acacia_audio_device::command_capture::AudioCommandApplication;
pub use acacia_audio_device::command_capture::AudioCommandCapture;
pub use acacia_audio_device::command_capture::AudioCommandCaptureLog;
pub use acacia_audio_device::command_capture::AudioCommandCaptureOptions;
pub use acacia_audio_device::command_capture::AudioCommandCaptureStatus;
pub use acacia_audio_device::command_capture::AudioCommandDisposition;
pub use acacia_audio_device::command_capture::AudioCommandRecord;
pub use acacia_audio_device::command_capture::AudioCommandReplay;
pub use acacia_audio_device::command_capture::AudioRecordedRenderBlock;
pub use acacia_audio_device::command_capture::CapturedCommand;
pub use acacia_audio_device::command_capture::GraphInputApplication;
pub use acacia_audio_device::command_capture::GraphInputDisposition;
pub use acacia_audio_device::command_capture::RecordedAnalyzer;
pub use acacia_audio_device::command_capture::RecordedAnalyzerBlock;
pub use acacia_audio_device::command_capture::RecordedAnalyzerCommand;
pub use acacia_audio_device::command_capture::RecordedAnalyzerDefinition;
pub use acacia_audio_device::command_capture::RecordedAnalyzerEvent;
pub use acacia_audio_device::command_capture::RecordedAnalyzerObservation;
pub use acacia_audio_device::command_capture::RecordedAudioCommand;
pub use acacia_audio_device::command_capture::RecordedBus;
pub use acacia_audio_device::command_capture::RecordedBusGraph;
pub use acacia_audio_device::command_capture::RecordedClipWrite;
pub use acacia_audio_device::command_capture::RecordedDeadline;
pub use acacia_audio_device::command_capture::RecordedDeadlineUpdate;
pub use acacia_audio_device::command_capture::RecordedDecision;
pub use acacia_audio_device::command_capture::RecordedEffect;
pub use acacia_audio_device::command_capture::RecordedEffectChain;
pub use acacia_audio_device::command_capture::RecordedEffectParameter;
pub use acacia_audio_device::command_capture::RecordedFade;
pub use acacia_audio_device::command_capture::RecordedFileWrite;
pub use acacia_audio_device::command_capture::RecordedGraph;
pub use acacia_audio_device::command_capture::RecordedGraphAsset;
pub use acacia_audio_device::command_capture::RecordedGraphClip;
pub use acacia_audio_device::command_capture::RecordedGraphClipSource;
pub use acacia_audio_device::command_capture::RecordedGraphInput;
pub use acacia_audio_device::command_capture::RecordedGraphReplacement;
pub use acacia_audio_device::command_capture::RecordedGraphReplacementState;
pub use acacia_audio_device::command_capture::RecordedGroupCheckpoint;
pub use acacia_audio_device::command_capture::RecordedGroupGate;
pub use acacia_audio_device::command_capture::RecordedMidiSampler;
pub use acacia_audio_device::command_capture::RecordedMixerCommand;
pub use acacia_audio_device::command_capture::RecordedMixerState;
pub use acacia_audio_device::command_capture::RecordedMixerVoice;
pub use acacia_audio_device::command_capture::RecordedModulator;
pub use acacia_audio_device::command_capture::RecordedOcclusionFilter;
pub use acacia_audio_device::command_capture::RecordedPendingSeek;
pub use acacia_audio_device::command_capture::RecordedPendingStop;
pub use acacia_audio_device::command_capture::RecordedPlayback;
pub use acacia_audio_device::command_capture::RecordedPreparedCommand;
pub use acacia_audio_device::command_capture::RecordedPreparedVoice;
pub use acacia_audio_device::command_capture::RecordedReverbSends;
pub use acacia_audio_device::command_capture::RecordedReverbZones;
pub use acacia_audio_device::command_capture::RecordedScheduledTime;
pub use acacia_audio_device::command_capture::RecordedSidechainHistory;
pub use acacia_audio_device::command_capture::RecordedSnapshotLayer;
pub use acacia_audio_device::command_capture::RecordedSnapshotMix;
pub use acacia_audio_device::command_capture::RecordedSnapshotRamp;
pub use acacia_audio_device::command_capture::RecordedSource;
pub use acacia_audio_device::command_capture::RecordedSpatialListener;
pub use acacia_audio_device::command_capture::RecordedSpatialVoice;
pub use acacia_audio_device::command_capture::RecordedSpatializers;
pub use acacia_audio_device::command_capture::RecordedStream;
pub use acacia_audio_device::command_capture::RecordedStreamEvent;
pub use acacia_audio_device::command_capture::RecordedStreamObservation;
pub use acacia_audio_device::command_capture::RecordedStreamReadStatus;
pub use acacia_audio_device::command_capture::RecordedStreamReplacement;
pub use acacia_audio_device::command_capture::RecordedStreamRoute;
pub use acacia_audio_device::command_capture::RecordedTimeStretch;
pub use acacia_audio_device::command_capture::RecordedTimedCommand;
pub use acacia_audio_device::command_capture::RecordedTransition;
pub use acacia_audio_device::command_capture::RecordedTransitionBridge;
pub use acacia_audio_device::command_capture::RecordedTransitionBridgeState;
pub use acacia_audio_device::command_capture::RecordedTransitionCheckpoint;
pub use acacia_audio_device::command_capture::RecordedTransitionProgress;
pub use acacia_audio_device::command_capture::RecordedVca;
pub use acacia_audio_device::command_capture::RecordedVoiceGroup;
pub use acacia_audio_device::command_capture::RecordedVoiceStart;
pub use acacia_audio_device::command_capture::RecordedVoiceTransport;

#[cfg(test)]
#[path = "tests/command_capture.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "tests/seams/command_capture/analyzers.rs"]
pub(crate) mod analyzers;

#[cfg(test)]
#[path = "tests/seams/command_capture/checkpoint.rs"]
pub(crate) mod checkpoint;

#[cfg(test)]
#[path = "tests/seams/command_capture/stream.rs"]
pub(crate) mod stream;

#[cfg(test)]
#[path = "tests/seams/command_capture/commands.rs"]
pub(crate) mod commands;

#[cfg(test)]
#[path = "tests/seams/command_capture/transition_voice.rs"]
pub(crate) mod transition_voice;

#[cfg(test)]
#[path = "tests/seams/command_capture/transition.rs"]
pub(crate) mod transition;

#[cfg(test)]
#[path = "tests/seams/command_capture/source.rs"]
pub(crate) mod source;

#[cfg(test)]
#[path = "tests/seams/command_capture/bus_graph.rs"]
pub(crate) mod bus_graph;

#[cfg(test)]
#[path = "tests/seams/command_capture/graph_clips.rs"]
pub(crate) mod graph_clips;

#[cfg(test)]
#[path = "tests/seams/command_capture/replay.rs"]
pub(crate) mod replay;

#[cfg(test)]
use crate::AudioCommand;
#[cfg(test)]
use acacia_audio_core::AudioError;
