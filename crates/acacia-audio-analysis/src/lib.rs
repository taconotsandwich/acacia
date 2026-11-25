//! Signal analysis for the game.
//!
//! The taps here watch a bus from the render thread and publish what they
//! measure through lock-free shared state, so the game reads the latest
//! result at its own pace and the callback never waits. They are started
//! and stopped through `acacia-audio-mixer`.

#[cfg(feature = "test-support")]
macro_rules! test_access {
    ($(#[$attr:meta])* $vis:vis $kind:ident $($rest:tt)*) => {$(#[$attr])* pub $kind $($rest)*};
}
#[cfg(not(feature = "test-support"))]
macro_rules! test_access {
    ($(#[$attr:meta])* $vis:vis $kind:ident $($rest:tt)*) => {$(#[$attr])* $vis $kind $($rest)*};
}

#[cfg(feature = "test-support")]
pub mod analyzer;
#[cfg(not(feature = "test-support"))]
mod analyzer;
pub use analyzer::{AnalyzerSlots, empty_slots};
pub use analyzer::{AudioAnalyzer, MAX_BUS_ANALYZERS};

#[cfg(feature = "analysis")]
#[cfg(feature = "test-support")]
pub mod constant_q;
#[cfg(feature = "analysis")]
#[cfg(not(feature = "test-support"))]
mod constant_q;
#[cfg(feature = "test-support")]
pub mod envelope;
#[cfg(not(feature = "test-support"))]
mod envelope;
#[cfg(feature = "test-support")]
pub mod loudness;
#[cfg(not(feature = "test-support"))]
mod loudness;
#[cfg(feature = "test-support")]
pub mod memory;
#[cfg(not(feature = "test-support"))]
mod memory;
#[cfg(feature = "test-support")]
pub mod offline;
#[cfg(not(feature = "test-support"))]
mod offline;
pub mod snapshot;
pub use envelope::{
    EnvelopeAnalyzer, EnvelopeMode, EnvelopeOptions, EnvelopeShared, EnvelopeSnapshot,
};
pub use offline::{
    AudioClipAnalysis, AudioClipAnalysisOptions, AudioClipAnalysisProgress, AudioClipAnalysisState,
};
#[cfg(feature = "analysis")]
#[cfg(feature = "test-support")]
pub mod onset;
#[cfg(feature = "analysis")]
#[cfg(not(feature = "test-support"))]
mod onset;
#[cfg(feature = "analysis")]
#[cfg(feature = "test-support")]
pub mod spectrum;
#[cfg(feature = "analysis")]
#[cfg(not(feature = "test-support"))]
mod spectrum;
#[cfg(feature = "analysis")]
pub use constant_q::{ConstantQAnalyzer, ConstantQOptions, ConstantQShared, ConstantQSnapshot};
pub use loudness::{LoudnessAnalyzer, LoudnessHistogram, LoudnessShared, LoudnessSnapshot};
#[cfg(feature = "analysis")]
pub use onset::{OnsetAnalyzer, OnsetEvent, OnsetOptions, OnsetShared, OnsetSnapshot};
#[cfg(feature = "analysis")]
pub use spectrum::{
    MAX_SPECTRUM_WINDOW, MIN_SPECTRUM_WINDOW, SpectrumAnalyzer, SpectrumOptions, SpectrumShared,
    SpectrumSnapshot, SpectrumWindow,
};

#[derive(Debug, Clone, PartialEq)]
pub enum RecordedAnalysisDefinition {
    Envelope {
        options: EnvelopeOptions,
        sample_rate: u32,
    },
    Loudness {
        layout: acacia_audio_core::SpeakerLayout,
        sample_rate: u32,
    },
    #[cfg(feature = "analysis")]
    Spectrum {
        options: SpectrumOptions,
        sample_rate: u32,
    },
    #[cfg(feature = "analysis")]
    ConstantQ {
        options: ConstantQOptions,
        sample_rate: u32,
    },
    #[cfg(feature = "analysis")]
    Onset {
        options: OnsetOptions,
        sample_rate: u32,
    },
}

pub type AnalysisRecording =
    acacia_audio_capture_api::AnalyzerRecording<RecordedAnalysisDefinition>;

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;
