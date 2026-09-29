/// Extra history storage for a raw voice command with more than eight source
/// channels. Prepare it before enqueueing the command; reclamation follows the voice.
#[derive(Debug, Default)]
pub struct PreparedResampleHistory {
    samples: Option<Box<[f32]>>,
}

impl PreparedResampleHistory {
    pub fn new(channels: u16) -> Result<Self, crate::AudioError> {
        if channels == 0 || usize::from(channels) > crate::MAX_AUDIO_CHANNELS {
            return Err(crate::channels::invalid(
                "resampling requires 1..=64 source channels",
            ));
        }
        Ok(Self {
            samples: (channels > 8)
                .then(|| vec![0.0; super::filter::HALF * usize::from(channels)].into_boxed_slice()),
        })
    }

    pub(crate) fn supports(&self, channels: usize) -> bool {
        channels > 0
            && channels
                <= self
                    .samples
                    .as_ref()
                    .map_or(8, |samples| samples.len() / super::filter::HALF)
    }
}

#[derive(Debug)]
pub(crate) struct ResampleHistory {
    samples: [f32; super::filter::HALF * 8],
    prepared: PreparedResampleHistory,
    len: usize,
}

impl Default for ResampleHistory {
    fn default() -> Self {
        Self {
            samples: [0.0; super::filter::HALF * 8],
            prepared: Default::default(),
            len: 0,
        }
    }
}

impl ResampleHistory {
    pub(crate) fn new(prepared: PreparedResampleHistory) -> Self {
        Self {
            prepared,
            ..Default::default()
        }
    }

    pub(crate) fn supports(&self, channels: usize) -> bool {
        self.prepared.supports(channels)
    }

    pub(crate) fn clear(&mut self) {
        self.len = 0;
    }

    pub(crate) fn samples(&self) -> &[f32] {
        &self.prepared.samples.as_deref().unwrap_or(&self.samples)[..self.len]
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
        assert!(self.supports(channels));
        let count = consumed.min(input.len() / stride) * channels;
        let keep = super::filter::HALF * channels;
        let new_count = count.min(keep);
        let old_count = self.len.min(keep - new_count);
        let samples = self
            .prepared
            .samples
            .as_deref_mut()
            .unwrap_or(&mut self.samples);
        samples.copy_within(self.len - old_count..self.len, 0);
        for (frame, destination) in samples[old_count..old_count + new_count]
            .chunks_exact_mut(channels)
            .enumerate()
        {
            let start = ((count - new_count) / channels + frame) * stride + range.start;
            destination.copy_from_slice(&input[start..start + channels]);
        }
        self.len = old_count + new_count;
    }
}
