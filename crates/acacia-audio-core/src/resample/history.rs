use crate::memory::AudioMemoryInternal;
/// Extra history storage for a raw voice command with more than eight source
/// channels. Prepare it before enqueueing the command; reclamation follows the voice.
#[derive(Debug, Default)]
pub struct PreparedResampleHistory {
    samples: Option<Box<[f32]>>,
    _reservation: Option<crate::memory::MemoryReservation>,
}

impl PreparedResampleHistory {
    pub fn new(channels: u16, memory: &crate::AudioMemory) -> Result<Self, crate::AudioError> {
        validate_channels(channels)?;
        let reservation = (channels > 8)
            .then(|| memory.reserve(crate::AudioMemoryCategory::Dsp, Self::storage_bytes(channels) as u64))
            .transpose()?;
        Self::from_admitted(channels, reservation)
    }
}

#[derive(Debug)]
pub struct ResampleHistory {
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
    pub fn new(prepared: PreparedResampleHistory) -> Self {
        Self {
            prepared,
            ..Default::default()
        }
    }

    pub fn supports(&self, channels: usize) -> bool {
        self.prepared.supports(channels)
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }

    pub fn samples(&self) -> &[f32] {
        &self.prepared.samples.as_deref().unwrap_or(&self.samples)[..self.len]
    }

    pub fn validate_recorded(samples: &[u32], channels: u16) -> Result<(), crate::AudioError> {
        let channels = usize::from(channels);
        if channels == 0
            || channels > crate::MAX_AUDIO_CHANNELS
            || samples.len() > super::filter::HALF * channels
            || !samples.len().is_multiple_of(channels)
        {
            return Err(crate::channels::invalid("invalid recorded resampling history"));
        }
        Ok(())
    }

    pub fn restore_recorded(&mut self, samples: &[u32], channels: u16) -> Result<(), crate::AudioError> {
        Self::validate_recorded(samples, channels)?;
        if !self.supports(usize::from(channels)) {
            return Err(crate::channels::invalid(
                "recorded resampling history exceeds prepared capacity",
            ));
        }
        let storage = self.prepared.samples.as_deref_mut().unwrap_or(&mut self.samples);
        for (destination, bits) in storage.iter_mut().zip(samples) {
            *destination = f32::from_bits(*bits);
        }
        self.len = samples.len();
        Ok(())
    }

    /// What `samples` would be after `advance` with the same arguments, in two
    /// parts, without changing the history.
    pub fn samples_after<'a>(&'a self, input: &'a [f32], consumed: usize, channels: usize) -> [&'a [f32]; 2] {
        let samples = self.samples();
        let count = consumed.min(input.len() / channels) * channels;
        let keep = super::filter::HALF * channels;
        let new_count = count.min(keep);
        let old_count = samples.len().min(keep - new_count);
        [&samples[samples.len() - old_count..], &input[count - new_count..count]]
    }

    pub fn advance(&mut self, input: &[f32], consumed: usize, channels: usize) {
        self.advance_channels(input, consumed, channels, 0..channels);
    }

    pub fn advance_channels(&mut self, input: &[f32], consumed: usize, stride: usize, range: std::ops::Range<usize>) {
        let channels = range.len();
        assert!(self.supports(channels));
        let count = consumed.min(input.len() / stride) * channels;
        let keep = super::filter::HALF * channels;
        let new_count = count.min(keep);
        let old_count = self.len.min(keep - new_count);
        let samples = self.prepared.samples.as_deref_mut().unwrap_or(&mut self.samples);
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

fn validate_channels(channels: u16) -> Result<(), crate::AudioError> {
    if channels == 0 || usize::from(channels) > crate::MAX_AUDIO_CHANNELS {
        return Err(crate::channels::invalid("resampling requires 1..=64 source channels"));
    }
    Ok(())
}

pub trait PreparedResampleHistoryInternal: Sized {
    fn storage_bytes(channels: u16) -> usize;
    fn from_admitted(
        channels: u16,
        reservation: Option<crate::memory::MemoryReservation>,
    ) -> Result<Self, crate::AudioError>;
    fn supports(&self, channels: usize) -> bool;
}

impl PreparedResampleHistoryInternal for PreparedResampleHistory {
    fn storage_bytes(channels: u16) -> usize {
        if channels > 8 {
            super::filter::HALF * channels as usize * size_of::<f32>()
        } else {
            0
        }
    }

    fn from_admitted(
        channels: u16,
        reservation: Option<crate::memory::MemoryReservation>,
    ) -> Result<Self, crate::AudioError> {
        validate_channels(channels)?;
        Ok(Self {
            samples: (channels > 8).then(|| vec![0.0; super::filter::HALF * usize::from(channels)].into_boxed_slice()),
            _reservation: reservation,
        })
    }

    fn supports(&self, channels: usize) -> bool {
        channels > 0
            && channels
                <= self
                    .samples
                    .as_ref()
                    .map_or(8, |samples| samples.len() / super::filter::HALF)
    }
}

#[cfg(test)]
#[path = "../tests/resample_history_memory.rs"]
mod tests;
