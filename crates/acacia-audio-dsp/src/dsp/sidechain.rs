use acacia_audio_core::{AudioError, MAX_AUDIO_CHANNELS};

/// Borrowed interleaved detector input. Missing frames are silent; the delay
/// identifies how far its source clock trails the program's current frame.
#[derive(Clone, Copy)]
pub struct DspSidechain<'a> {
    samples: &'a [f32],
    channels: usize,
    first: u64,
    end: u64,
    start: u64,
    delay: usize,
    origin_delay: usize,
}

impl<'a> DspSidechain<'a> {
    pub fn new(samples: &'a [f32], channels: usize) -> Result<Self, AudioError> {
        if channels == 0 || channels > MAX_AUDIO_CHANNELS || !samples.len().is_multiple_of(channels)
        {
            return Err(AudioError::InvalidParameter {
                name: "sidechain PCM",
                reason: "requires complete frames and a supported channel count",
            });
        }
        Ok(Self {
            samples,
            channels,
            first: 0,
            end: (samples.len() / channels) as u64,
            start: 0,
            delay: 0,
            origin_delay: 0,
        })
    }

    pub fn channels(self) -> usize {
        self.channels
    }

    pub fn delay_frames(self) -> usize {
        self.delay
    }

    /// Samples of one detector frame, or `None` for unavailable history.
    pub fn frame(self, index: usize) -> Option<&'a [f32]> {
        let sample = self
            .start
            .checked_add(index as u64)?
            .checked_sub(self.delay as u64)?;
        let sample = sample.checked_sub(self.origin_delay as u64)?;
        if sample < self.first || sample >= self.end || self.channels == 0 {
            return None;
        }
        let frames = self.samples.len() / self.channels;
        if frames == 0 {
            return None;
        }
        let offset = (sample % frames as u64) as usize * self.channels;
        self.samples.get(offset..offset + self.channels)
    }
}

pub trait DspSidechainInternal<'a>: Sized {
    fn at(self, frame: usize) -> Self;

    fn delayed_origin(self, frames: usize) -> Self;

    fn history(
        samples: &'a [f32],
        channels: usize,
        range: std::ops::Range<u64>,
        start: u64,
        delay: usize,
    ) -> Self;
}

impl<'a> DspSidechainInternal<'a> for DspSidechain<'a> {
    fn at(self, frame: usize) -> Self {
        Self {
            start: self.start.saturating_add(frame as u64),
            ..self
        }
    }

    fn delayed_origin(self, frames: usize) -> Self {
        Self {
            origin_delay: frames,
            ..self
        }
    }

    fn history(
        samples: &'a [f32],
        channels: usize,
        range: std::ops::Range<u64>,
        start: u64,
        delay: usize,
    ) -> Self {
        Self {
            samples,
            channels,
            first: range.start,
            end: range.end,
            start,
            delay,
            origin_delay: 0,
        }
    }
}
