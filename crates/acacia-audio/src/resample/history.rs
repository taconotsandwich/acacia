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
        let count = consumed.min(input.len() / channels) * channels;
        let keep = super::filter::HALF * channels;
        let new_count = count.min(keep);
        let old_count = self.len.min(keep - new_count);
        self.samples.copy_within(self.len - old_count..self.len, 0);
        self.samples[old_count..old_count + new_count]
            .copy_from_slice(&input[count - new_count..count]);
        self.len = old_count + new_count;
    }
}
