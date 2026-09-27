//! Analysis taps on buses.
//!
//! A [`BusAnalyzer`] watches a bus's post-fader output without changing
//! it, the way the bus meter does, and hands what it finds to the game
//! through state it owns. Each bus carries a few analyzer slots so a tap
//! is installed and retired through commands like an effect: the render
//! thread swaps the box in place and the old one is reclaimed off the
//! callback.

use std::fmt;

/// Analyzer slots per bus: spectrum, loudness, file capture, and PCM readers.
pub const MAX_BUS_ANALYZERS: usize = 3 + crate::pcm::MAX_SUBSCRIPTIONS;

/// An observer of a bus's output. It runs on the render thread after the
/// fader and the meter, so it must not allocate, lock, or block.
pub trait BusAnalyzer: Send + 'static {
    /// Look at one interleaved block; `start_sample` is the output DSP
    /// clock at its first frame.
    fn analyze(&mut self, samples: &[f32], channels: usize, sample_rate: u32, start_sample: u64);
    /// Forget everything seen so far.
    fn reset(&mut self);
    fn name(&self) -> &'static str;
}

impl fmt::Debug for dyn BusAnalyzer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

pub(crate) type AnalyzerSlots = [Option<Box<dyn BusAnalyzer>>; MAX_BUS_ANALYZERS];

pub(crate) fn empty_slots() -> AnalyzerSlots {
    std::array::from_fn(|_| None)
}

#[cfg(test)]
#[path = "../tests/mixer/analysis.rs"]
mod tests;
