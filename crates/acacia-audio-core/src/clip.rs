use acacia_core::{Asset, Resource};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(crate) mod generated;
pub(crate) mod metadata;
pub use generated::Waveform;
pub use metadata::{AudioClipMetadata, AudioCue, AudioSampleLoop};

/// The format tag an imported clip carries. The discriminants are persisted by
/// `stream::imported`, so existing values never move.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AudioCodec {
    Wav = 0,
    Vorbis = 1,
    Opus = 2,
    Flac = 3,
    Qoa = 4,
    Mp3 = 5,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AudioClipLoadType {
    Buffer,
    Streaming,
}

#[derive(Debug, Clone)]
pub enum AudioClipData {
    Buffer(Arc<[f32]>),
    Streaming {
        path: Arc<Path>,
        codec: AudioCodec,
        encoded: Option<Arc<[u8]>>,
    },
}

impl AudioClipData {
    pub fn load_type(&self) -> AudioClipLoadType {
        match self {
            AudioClipData::Buffer(_) => AudioClipLoadType::Buffer,
            AudioClipData::Streaming { .. } => AudioClipLoadType::Streaming,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AudioClip {
    pub metadata: Arc<AudioClipMetadata>,
    pub load_type: AudioClipLoadType,
    pub data: AudioClipData,
    pub sample_rate: u32,
    pub channels: u16,
    pub frames: u64,
    pub duration: f64,
}

impl AudioClip {
    /// Resident sample payload only; shared clones refer to the same bytes.
    pub fn sample_bytes(&self) -> u64 {
        match &self.data {
            AudioClipData::Buffer(samples) => std::mem::size_of_val(samples.as_ref()) as u64,
            AudioClipData::Streaming { encoded, .. } => {
                encoded.as_ref().map_or(0, |bytes| bytes.len() as u64)
            }
        }
    }

    pub fn ambisonic_format(&self) -> Option<crate::AmbisonicFormat> {
        self.metadata.ambisonic_format
    }

    /// Label the four PCM channels as a soundfield, or clear the label to
    /// restore ordinary channel mixing. Samples are shared without conversion.
    pub fn with_ambisonic_format(
        mut self,
        format: Option<crate::AmbisonicFormat>,
    ) -> Result<Self, crate::AudioError> {
        if format.is_some() && self.channels != 4 {
            return Err(crate::channels::invalid(
                "ambisonic clips require four channels",
            ));
        }
        let metadata = Arc::make_mut(&mut self.metadata);
        metadata.ambisonic_format = format;
        if format.is_some() {
            metadata.speaker_layout = None;
        }
        Ok(self)
    }

    pub fn speaker_layout(&self) -> Result<crate::SpeakerLayout, crate::AudioError> {
        if self.ambisonic_format().is_some() {
            if self.channels != 4 {
                return Err(crate::channels::invalid(
                    "ambisonic clips require four channels",
                ));
            }
            return crate::SpeakerLayout::discrete(4);
        }
        match &self.metadata.speaker_layout {
            Some(layout) if layout.channels() != usize::from(self.channels) => Err(
                crate::channels::invalid("clip speaker layout must match its channel count"),
            ),
            Some(layout) => Ok(layout.clone()),
            None => crate::SpeakerLayout::for_channels(self.channels),
        }
    }

    pub fn with_speaker_layout(
        mut self,
        layout: crate::SpeakerLayout,
    ) -> Result<Self, crate::AudioError> {
        if layout.channels() != usize::from(self.channels) {
            return Err(crate::channels::invalid(
                "clip speaker layout must match its channel count",
            ));
        }
        if self.ambisonic_format().is_some() {
            return Err(crate::channels::invalid(
                "clear the ambisonic format before assigning speaker positions",
            ));
        }
        Arc::make_mut(&mut self.metadata).speaker_layout = Some(layout);
        Ok(self)
    }

    pub fn buffered(
        data: Arc<[f32]>,
        sample_rate: u32,
        channels: u16,
        frames: u64,
        duration: f64,
    ) -> Self {
        Self {
            metadata: Default::default(),
            load_type: AudioClipLoadType::Buffer,
            data: AudioClipData::Buffer(data),
            sample_rate,
            channels,
            frames,
            duration,
        }
    }

    pub fn streaming(
        path: PathBuf,
        codec: AudioCodec,
        sample_rate: u32,
        channels: u16,
        frames: u64,
        duration: f64,
    ) -> Self {
        Self {
            metadata: Default::default(),
            load_type: AudioClipLoadType::Streaming,
            data: AudioClipData::Streaming {
                path: path.into(),
                codec,
                encoded: None,
            },
            sample_rate,
            channels,
            frames,
            duration,
        }
    }

    pub fn streaming_encoded(
        path: PathBuf,
        codec: AudioCodec,
        encoded: Arc<[u8]>,
        sample_rate: u32,
        channels: u16,
        frames: u64,
        duration: f64,
    ) -> Self {
        Self {
            metadata: Default::default(),
            load_type: AudioClipLoadType::Streaming,
            data: AudioClipData::Streaming {
                path: path.into(),
                codec,
                encoded: Some(encoded),
            },
            sample_rate,
            channels,
            frames,
            duration,
        }
    }

    pub fn load_type_matches_data(&self) -> bool {
        self.load_type == self.data.load_type()
    }
}

impl Resource for AudioClip {}
impl Asset for AudioClip {
    const TYPE_NAME: &'static str = "acacia.audio.audioclip";
}

#[cfg(test)]
#[path = "tests/clip/mod.rs"]
mod tests;
