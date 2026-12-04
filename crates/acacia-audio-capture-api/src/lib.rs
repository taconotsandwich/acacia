#![forbid(unsafe_code)]

pub mod analyzer;
pub mod analyzer_recording;
pub mod decision;
pub mod document;
pub mod json;
pub mod observations;
pub mod receipt;
pub mod sidechain;
pub mod snapshot;
pub mod storage;
pub mod stream;
pub mod timeline;
pub mod types;
pub mod voice;

pub use analyzer::{
    RecordedAnalyzerBlock, RecordedAnalyzerEvent, RecordedAnalyzerObservation, RecordedClipWrite, RecordedFileWrite,
};
pub use analyzer_recording::{AnalyzerRecording, AnalyzerRecordingState, AnalyzerReplay, AnalyzerTrace};
pub use decision::{DecisionTrace, RecordedDecision, ReplayFailure};
pub use document::{AudioCommandCaptureLog, AudioCommandRecord, CaptureDocument};
pub use json::JsonStorage;
pub use receipt::{CapturedCommand, CheckpointCapture, CommandRecorder, Receipt, RenderPosition};
pub use sidechain::RecordedSidechainHistory;
pub use snapshot::BorrowedSampleBits;
pub use stream::{
    CaptureEventHeader, RecordedStream, RecordedStreamEvent, RecordedStreamObservation, RecordedStreamReadStatus,
    RecordedStreamReplacement, StreamReplay, StreamTrace, StreamingVoiceCursor,
};
pub use timeline::{AudioRecordedRenderBlock, Timeline};
pub use types::{
    AudioCheckpointStatus, AudioCommandApplication, AudioCommandCaptureOptions, AudioCommandCaptureStatus,
    AudioCommandDisposition,
};
pub use voice::{FadeState, RecordedFade, RecordedGroupGate};

pub trait AudioCommandCaptureInternal: Sized {
    #[cfg(feature = "script-bridge")]
    fn memory(&self) -> &acacia_audio_core::AudioMemory;
}

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;
