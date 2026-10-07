use std::{ops::Deref, sync::Arc};

use crate::{AudioConfig, AudioError, AudioMemory, AudioMemoryCategory, Speaker, SpeakerLayout};

/// Retained render metadata shared by the mixer, control state and output.
#[derive(Debug)]
pub(crate) struct PreparedLayout {
    layout: SpeakerLayout,
    _reservation: crate::memory::MemoryReservation,
}

impl PreparedLayout {
    pub(crate) fn from_config(
        config: &AudioConfig,
        memory: &AudioMemory,
    ) -> Result<Arc<Self>, AudioError> {
        match &config.mix_layout {
            Some(layout) => Self::copy(layout, memory),
            None => Self::for_channels(2, memory),
        }
    }

    fn copy(layout: &SpeakerLayout, memory: &AudioMemory) -> Result<Arc<Self>, AudioError> {
        let speakers = layout.speakers().map_or(0, <[Speaker]>::len);
        Self::build(speakers, memory, || Ok(layout.clone()))
    }

    pub(crate) fn for_channels(
        channels: u16,
        memory: &AudioMemory,
    ) -> Result<Arc<Self>, AudioError> {
        if channels == 0 || usize::from(channels) > crate::MAX_AUDIO_CHANNELS {
            return Err(crate::channels::invalid("channel count must be in 1..=64"));
        }
        let speakers = if channels <= 2 {
            usize::from(channels)
        } else {
            0
        };
        Self::build(speakers, memory, || SpeakerLayout::for_channels(channels))
    }

    fn build(
        speakers: usize,
        memory: &AudioMemory,
        create: impl FnOnce() -> Result<SpeakerLayout, AudioError>,
    ) -> Result<Arc<Self>, AudioError> {
        let bytes = crate::memory::arc_storage_bytes::<Self>() + speakers * size_of::<Speaker>();
        let reservation = memory.reserve(AudioMemoryCategory::Dsp, bytes as u64)?;
        Ok(Arc::new(Self {
            layout: create()?,
            _reservation: reservation,
        }))
    }

    pub(crate) fn layout(&self) -> &SpeakerLayout {
        &self.layout
    }
}

impl Deref for PreparedLayout {
    type Target = SpeakerLayout;
    fn deref(&self) -> &Self::Target {
        &self.layout
    }
}

#[cfg(test)]
#[path = "../tests/mixer/prepared_layout.rs"]
mod tests;
