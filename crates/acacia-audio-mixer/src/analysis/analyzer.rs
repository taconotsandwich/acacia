//! Analysis taps on rendered audio.
//!
//! An [`AudioAnalyzer`] watches post-fader output without changing
//! it, the way the bus meter does, and hands what it finds to the game
//! through state it owns. Each bus carries a few analyzer slots so a tap
//! is installed and retired through commands like an effect: the render
//! thread swaps the box in place and the old one is reclaimed off the
//! callback.

use std::fmt;

/// Analyzer slots per bus: spectrum, loudness, file capture, PCM readers,
/// constant-Q, envelope, and onset detection.
pub const MAX_BUS_ANALYZERS: usize = 6 + crate::pcm::MAX_SUBSCRIPTIONS;

/// An observer of rendered PCM. It runs on the render thread, so its
/// methods must not allocate, lock, or block.
pub trait AudioAnalyzer: Send + 'static {
    /// Look at one interleaved block; `start_sample` is the output DSP
    /// clock at its first frame.
    fn analyze(&mut self, samples: &[f32], channels: usize, sample_rate: u32, start_sample: u64);
    /// Forget everything seen so far.
    fn reset(&mut self);
    /// Mark the source ended before the box is reclaimed off the render thread.
    fn finish(&self) {}
    fn name(&self) -> &'static str;
    fn recording(&self) -> Option<&crate::command_capture::AnalyzerRecording> {
        None
    }
    fn recording_mut(&mut self) -> Option<&mut crate::command_capture::AnalyzerRecording> {
        None
    }
    fn snapshot_size(&self) -> Result<usize, acacia_audio_effects::DspSnapshotError> {
        Err(acacia_audio_effects::DspSnapshotError::Unsupported)
    }
    fn write_snapshot(
        &self,
        _output: &mut dyn std::io::Write,
    ) -> Result<usize, acacia_audio_effects::DspSnapshotError> {
        Err(acacia_audio_effects::DspSnapshotError::Unsupported)
    }
    fn restore_snapshot(
        &mut self,
        _input: &[u8],
    ) -> Result<(), acacia_audio_effects::DspSnapshotError> {
        Err(acacia_audio_effects::DspSnapshotError::Unsupported)
    }
}

impl fmt::Debug for dyn AudioAnalyzer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}
test_access! {

pub(crate) type AnalyzerSlots = [Option<Box<dyn AudioAnalyzer>>; MAX_BUS_ANALYZERS];
}

test_access! {

pub(crate) fn empty_slots() -> AnalyzerSlots {
    std::array::from_fn(|_| None)
}
}

#[cfg(test)]
#[path = "../tests/analysis/analyzer.rs"]
mod tests;
