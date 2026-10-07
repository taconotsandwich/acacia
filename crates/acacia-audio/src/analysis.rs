//! Signal analysis for the game.
//!
//! The taps here watch a bus from the render thread and publish what they
//! measure through lock-free shared state, so the game reads the latest
//! result at its own pace and the callback never waits. They are started
//! and stopped through [`AudioMixer`](crate::AudioMixer).

#[cfg(feature = "analysis")]
mod constant_q;
mod envelope;
mod loudness;
mod memory;
mod offline;
pub(crate) mod snapshot;
pub(crate) use envelope::{EnvelopeAnalyzer, EnvelopeShared};
pub use envelope::{EnvelopeMode, EnvelopeOptions, EnvelopeSnapshot};
pub use offline::{
    AudioClipAnalysis, AudioClipAnalysisOptions, AudioClipAnalysisProgress, AudioClipAnalysisState,
};
#[cfg(feature = "analysis")]
mod onset;
#[cfg(feature = "analysis")]
mod spectrum;
#[cfg(feature = "analysis")]
pub(crate) use constant_q::{ConstantQAnalyzer, ConstantQShared};
#[cfg(feature = "analysis")]
pub use constant_q::{ConstantQOptions, ConstantQSnapshot};
#[cfg(feature = "analysis")]
pub(crate) use onset::{OnsetAnalyzer, OnsetShared};
#[cfg(feature = "analysis")]
pub use onset::{OnsetEvent, OnsetOptions, OnsetSnapshot};

pub(crate) use loudness::{LoudnessAnalyzer, LoudnessShared};
pub use loudness::{LoudnessHistogram, LoudnessSnapshot};
#[cfg(feature = "analysis")]
pub use spectrum::{
    MAX_SPECTRUM_WINDOW, MIN_SPECTRUM_WINDOW, SpectrumOptions, SpectrumSnapshot, SpectrumWindow,
};
#[cfg(feature = "analysis")]
pub(crate) use spectrum::{SpectrumAnalyzer, SpectrumShared};

#[cfg(test)]
#[path = "tests/analysis/mod.rs"]
mod tests;
