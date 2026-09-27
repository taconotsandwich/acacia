#[derive(Debug)]
pub(crate) struct ResampleHistory {
    samples: [f32; super::filter::HALF * 8],
    len: usize,
}

impl Default for ResampleHistory {
    fn default() -> Self {
        Self {
            samples: [0.0; super::filter::HALF * 8],
            len: 0,
        }
    }
}

impl ResampleHistory {
    pub(crate) fn clear(&mut self) {
        self.len = 0;
    }

    pub(crate) fn samples(&self) -> &[f32] {
        &self.samples[..self.len]
    }

    pub(crate) fn advance(&mut self, input: &[f32], consumed: usize, channels: usize) {
        self.advance_channels(input, consumed, channels, 0..channels);
    }

    pub(crate) fn advance_channels(
        &mut self,
        input: &[f32],
        consumed: usize,
        stride: usize,
        range: std::ops::Range<usize>,
    ) {
        let channels = range.len();
        let count = consumed.min(input.len() / stride) * channels;
        let keep = super::filter::HALF * channels;
        let new_count = count.min(keep);
        let old_count = self.len.min(keep - new_count);
        self.samples.copy_within(self.len - old_count..self.len, 0);
        for (frame, destination) in self.samples[old_count..old_count + new_count]
            .chunks_exact_mut(channels)
            .enumerate()
        {
            let start = ((count - new_count) / channels + frame) * stride + range.start;
            destination.copy_from_slice(&input[start..start + channels]);
        }
        self.len = old_count + new_count;
    }
}
