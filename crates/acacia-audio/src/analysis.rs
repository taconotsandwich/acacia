//! Signal analysis for the game.
//!
//! The taps here watch a bus from the render thread and publish what they
//! measure through lock-free shared state, so the game reads the latest
//! result at its own pace and the callback never waits. They are started
//! and stopped through [`AudioMixer`](crate::AudioMixer).

mod spectrum;

pub use spectrum::{
    MAX_SPECTRUM_WINDOW, MIN_SPECTRUM_WINDOW, SpectrumOptions, SpectrumSnapshot, SpectrumWindow,
};
pub(crate) use spectrum::{SpectrumAnalyzer, SpectrumShared};

#[cfg(test)]
#[path = "tests/analysis/mod.rs"]
mod tests;
