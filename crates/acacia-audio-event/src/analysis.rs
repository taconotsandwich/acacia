pub use acacia_audio_mixer::analysis::AudioClipAnalysis;
pub use acacia_audio_mixer::analysis::AudioClipAnalysisOptions;
pub use acacia_audio_mixer::analysis::AudioClipAnalysisProgress;
pub use acacia_audio_mixer::analysis::AudioClipAnalysisState;
#[cfg(feature = "analysis")]
pub use acacia_audio_mixer::analysis::ConstantQOptions;
#[cfg(feature = "analysis")]
pub use acacia_audio_mixer::analysis::ConstantQSnapshot;
pub use acacia_audio_mixer::analysis::EnvelopeMode;
pub use acacia_audio_mixer::analysis::EnvelopeOptions;
pub use acacia_audio_mixer::analysis::EnvelopeSnapshot;
pub use acacia_audio_mixer::analysis::LoudnessHistogram;
pub use acacia_audio_mixer::analysis::LoudnessSnapshot;
#[cfg(feature = "analysis")]
pub use acacia_audio_mixer::analysis::MAX_SPECTRUM_WINDOW;
#[cfg(feature = "analysis")]
pub use acacia_audio_mixer::analysis::MIN_SPECTRUM_WINDOW;
#[cfg(feature = "analysis")]
pub use acacia_audio_mixer::analysis::OnsetEvent;
#[cfg(feature = "analysis")]
pub use acacia_audio_mixer::analysis::OnsetOptions;
#[cfg(feature = "analysis")]
pub use acacia_audio_mixer::analysis::OnsetSnapshot;
#[cfg(feature = "analysis")]
pub use acacia_audio_mixer::analysis::SpectrumOptions;
#[cfg(feature = "analysis")]
pub use acacia_audio_mixer::analysis::SpectrumSnapshot;
#[cfg(feature = "analysis")]
pub use acacia_audio_mixer::analysis::SpectrumWindow;

#[cfg(test)]
#[path = "tests/analysis/mod.rs"]
pub(crate) mod tests;

#[cfg(all(test, feature = "analysis"))]
#[path = "tests/seams/analysis/onset.rs"]
pub(crate) mod onset;

#[cfg(test)]
#[path = "tests/seams/analysis/memory.rs"]
pub(crate) mod memory;

#[cfg(test)]
#[cfg(feature = "analysis")]
#[path = "tests/seams/analysis/constant_q.rs"]
pub(crate) mod constant_q;

#[cfg(test)]
#[path = "tests/seams/analysis/envelope.rs"]
pub(crate) mod envelope;

#[cfg(test)]
#[path = "tests/seams/analysis/loudness.rs"]
pub(crate) mod loudness;

#[cfg(test)]
#[path = "tests/seams/analysis/offline.rs"]
pub(crate) mod offline;

#[cfg(test)]
#[cfg(feature = "analysis")]
#[path = "tests/seams/analysis/spectrum.rs"]
pub(crate) mod spectrum;

#[cfg(all(test, feature = "analysis"))]
pub(crate) use acacia_audio_mixer::analysis::constant_q::{ConstantQAnalyzer, ConstantQShared};
#[cfg(test)]
pub(crate) use acacia_audio_mixer::analysis::envelope::{EnvelopeAnalyzer, EnvelopeShared};
#[cfg(test)]
pub(crate) use acacia_audio_mixer::analysis::loudness::{LoudnessAnalyzer, LoudnessShared};
#[cfg(all(test, feature = "analysis"))]
pub(crate) use acacia_audio_mixer::analysis::onset::OnsetAnalyzer;
#[cfg(all(test, feature = "analysis"))]
pub(crate) use acacia_audio_mixer::analysis::spectrum::{SpectrumAnalyzer, SpectrumShared};
#[cfg(all(test, feature = "analysis"))]
pub(crate) use onset::OnsetShared;
