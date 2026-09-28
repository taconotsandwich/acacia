#[derive(Debug, Default)]
pub(crate) struct SidechainHistory {
    levels: Box<[f32]>,
    delay_frames: usize,
    range: std::ops::Range<u64>,
}

impl SidechainHistory {
    pub(crate) fn prepare(&mut self, frames: usize) {
        if self.delay_frames != frames {
            self.delay_frames = frames;
            // Keep the delayed block while an upstream key records this block.
            self.levels = vec![0.0; frames.saturating_mul(2)].into_boxed_slice();
            self.reset();
        }
    }

    pub(crate) fn reset(&mut self) {
        self.range = 0..0;
    }

    pub(crate) fn record(&mut self, samples: &[f32], channels: usize, start: u64) {
        if self.levels.is_empty() || channels == 0 {
            return;
        }
        if start != self.range.end {
            self.range = start..start;
        }
        for (index, frame) in samples.chunks_exact(channels).enumerate() {
            let sample = start.saturating_add(index as u64);
            let slot = (sample % self.levels.len() as u64) as usize;
            self.levels[slot] = super::ducking::frame_rms(frame);
            self.range.end = sample.saturating_add(1);
        }
        self.range.start = self
            .range
            .start
            .max(self.range.end.saturating_sub(self.levels.len() as u64));
    }

    /// One fixed render-block delay allows keys from downstream buses and
    /// feedback routes without depending on the current callback's length.
    pub(crate) fn delayed(&self, sample: u64) -> f32 {
        let Some(sample) = sample
            .checked_sub(self.delay_frames as u64)
            .filter(|sample| self.range.contains(sample))
        else {
            return 0.0;
        };
        self.levels[(sample % self.levels.len() as u64) as usize]
    }
}
