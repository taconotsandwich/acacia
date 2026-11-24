//! Signal analysis for the game.
//!
//! The taps here watch a bus from the render thread and publish what they
//! measure through lock-free shared state, so the game reads the latest
//! result at its own pace and the callback never waits. They are started
//! and stopped through `acacia_audio::AudioMixer`.

#[cfg(feature = "test-support")]
pub mod analyzer;
#[cfg(not(feature = "test-support"))]
mod analyzer;
#[cfg(feature = "test-support")]
pub use analyzer::{AnalyzerSlots, empty_slots};
#[cfg(not(feature = "test-support"))]
pub(crate) use analyzer::{AnalyzerSlots, empty_slots};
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
#[cfg(feature = "test-support")]
pub mod snapshot;
#[cfg(not(feature = "test-support"))]
pub(crate) mod snapshot;
pub use envelope::{EnvelopeAnalyzer, EnvelopeShared};
pub use envelope::{EnvelopeMode, EnvelopeOptions, EnvelopeSnapshot};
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
pub use constant_q::{ConstantQAnalyzer, ConstantQShared};
#[cfg(feature = "analysis")]
pub use constant_q::{ConstantQOptions, ConstantQSnapshot};
#[cfg(feature = "analysis")]
pub use onset::{OnsetAnalyzer, OnsetShared};
#[cfg(feature = "analysis")]
pub use onset::{OnsetEvent, OnsetOptions, OnsetSnapshot};

pub use loudness::{LoudnessAnalyzer, LoudnessShared};
pub use loudness::{LoudnessHistogram, LoudnessSnapshot};
#[cfg(feature = "analysis")]
pub use spectrum::{
    MAX_SPECTRUM_WINDOW, MIN_SPECTRUM_WINDOW, SpectrumOptions, SpectrumSnapshot, SpectrumWindow,
};
#[cfg(feature = "analysis")]
pub use spectrum::{SpectrumAnalyzer, SpectrumShared};
