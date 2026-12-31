use crate::AudioError;
use glam::Vec3;
use serde::{Deserialize, Serialize};

pub mod ambisonics;
pub use ambisonics::AudioAmbisonicFormat;
pub(crate) mod matrix;
pub use matrix::AudioChannelMixMatrix;
mod prepared_matrix;
pub use prepared_matrix::PreparedMixMatrix;

pub const MAX_AUDIO_CHANNELS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum AudioSpeaker {
    FrontLeft,
    FrontRight,
    FrontCenter,
    LowFrequency,
    BackLeft,
    BackRight,
    FrontLeftOfCenter,
    FrontRightOfCenter,
    BackCenter,
    SideLeft,
    SideRight,
    TopCenter,
    TopFrontLeft,
    TopFrontCenter,
    TopFrontRight,
    TopBackLeft,
    TopBackCenter,
    TopBackRight,
}

impl AudioSpeaker {
    pub const ALL: [Self; 18] = [
        Self::FrontLeft,
        Self::FrontRight,
        Self::FrontCenter,
        Self::LowFrequency,
        Self::BackLeft,
        Self::BackRight,
        Self::FrontLeftOfCenter,
        Self::FrontRightOfCenter,
        Self::BackCenter,
        Self::SideLeft,
        Self::SideRight,
        Self::TopCenter,
        Self::TopFrontLeft,
        Self::TopFrontCenter,
        Self::TopFrontRight,
        Self::TopBackLeft,
        Self::TopBackCenter,
        Self::TopBackRight,
    ];

    pub fn from_id(id: u8) -> Result<Self, AudioError> {
        Self::ALL
            .get(usize::from(id))
            .copied()
            .ok_or_else(|| invalid("unknown speaker"))
    }
}

pub trait SpeakerInternal {
    fn position(self, has_rears: bool) -> Option<Vec3>;
}

impl SpeakerInternal for AudioSpeaker {
    /// The speaker's unit direction from the listener, with +Z forward and +Y
    /// up, or `None` for the LFE channel. Side speakers sit further back when
    /// the layout has no rear pair.
    fn position(self, has_rears: bool) -> Option<Vec3> {
        use AudioSpeaker::*;
        let (azimuth, elevation): (f32, f32) = match self {
            FrontLeft => (-30.0, 0.0),
            FrontRight => (30.0, 0.0),
            FrontCenter => (0.0, 0.0),
            LowFrequency => return None,
            BackLeft => (-135.0, 0.0),
            BackRight => (135.0, 0.0),
            FrontLeftOfCenter => (-15.0, 0.0),
            FrontRightOfCenter => (15.0, 0.0),
            BackCenter => (180.0, 0.0),
            SideLeft => (if has_rears { -90.0 } else { -110.0 }, 0.0),
            SideRight => (if has_rears { 90.0 } else { 110.0 }, 0.0),
            TopCenter => (0.0, 90.0),
            TopFrontLeft => (-45.0, 45.0),
            TopFrontCenter => (0.0, 45.0),
            TopFrontRight => (45.0, 45.0),
            TopBackLeft => (-135.0, 45.0),
            TopBackCenter => (180.0, 45.0),
            TopBackRight => (135.0, 45.0),
        };
        let (azimuth, elevation) = (azimuth.to_radians(), elevation.to_radians());
        Some(Vec3::new(
            azimuth.sin() * elevation.cos(),
            elevation.sin(),
            azimuth.cos() * elevation.cos(),
        ))
    }
}

/// Interleaved channel order. Discrete channels carry no speaker-position claim.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "LayoutData")]
pub struct AudioSpeakerLayout(LayoutData);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum LayoutData {
    Discrete { channels: u16 },
    Speakers { speakers: Vec<AudioSpeaker> },
}

impl TryFrom<LayoutData> for AudioSpeakerLayout {
    type Error = AudioError;
    fn try_from(data: LayoutData) -> Result<Self, Self::Error> {
        match data {
            LayoutData::Discrete { channels } => Self::discrete(channels),
            LayoutData::Speakers { speakers } => Self::new(speakers),
        }
    }
}

impl Serialize for AudioSpeakerLayout {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl AudioSpeakerLayout {
    pub fn discrete(channels: u16) -> Result<Self, AudioError> {
        if channels == 0 || usize::from(channels) > MAX_AUDIO_CHANNELS {
            return Err(invalid("channel count must be in 1..=64"));
        }
        Ok(Self(LayoutData::Discrete { channels }))
    }

    pub fn new(speakers: Vec<AudioSpeaker>) -> Result<Self, AudioError> {
        if speakers.is_empty() || speakers.len() > AudioSpeaker::ALL.len() {
            return Err(invalid("speaker layout must contain 1..=18 unique speakers"));
        }
        let mut mask = 0u32;
        for speaker in &speakers {
            let bit = 1 << *speaker as u8;
            if mask & bit != 0 {
                return Err(invalid("speaker layout contains a duplicate"));
            }
            mask |= bit;
        }
        Ok(Self(LayoutData::Speakers { speakers }))
    }

    pub fn channels(&self) -> usize {
        match &self.0 {
            LayoutData::Discrete { channels } => usize::from(*channels),
            LayoutData::Speakers { speakers } => speakers.len(),
        }
    }

    /// The most channels a layout holds.
    pub const MAX_CHANNELS: usize = MAX_AUDIO_CHANNELS;

    /// The channels carry no speaker positions.
    pub fn is_discrete(&self) -> bool {
        matches!(self.0, LayoutData::Discrete { .. })
    }

    pub(crate) fn storage_bytes(&self) -> usize {
        match &self.0 {
            LayoutData::Discrete { .. } => 0,
            LayoutData::Speakers { speakers } => speakers.capacity() * size_of::<AudioSpeaker>(),
        }
    }

    pub fn speakers(&self) -> Option<&[AudioSpeaker]> {
        match &self.0 {
            LayoutData::Discrete { .. } => None,
            LayoutData::Speakers { speakers } => Some(speakers),
        }
    }

    pub fn mono() -> Self {
        Self::standard(&[AudioSpeaker::FrontCenter])
    }
    pub fn stereo() -> Self {
        Self::standard(&[AudioSpeaker::FrontLeft, AudioSpeaker::FrontRight])
    }
    pub fn quad() -> Self {
        Self::standard(&[
            AudioSpeaker::FrontLeft,
            AudioSpeaker::FrontRight,
            AudioSpeaker::BackLeft,
            AudioSpeaker::BackRight,
        ])
    }
    pub fn surround_5_1() -> Self {
        Self::standard(&[
            AudioSpeaker::FrontLeft,
            AudioSpeaker::FrontRight,
            AudioSpeaker::FrontCenter,
            AudioSpeaker::LowFrequency,
            AudioSpeaker::SideLeft,
            AudioSpeaker::SideRight,
        ])
    }
    pub fn surround_7_1() -> Self {
        Self::standard(&[
            AudioSpeaker::FrontLeft,
            AudioSpeaker::FrontRight,
            AudioSpeaker::FrontCenter,
            AudioSpeaker::LowFrequency,
            AudioSpeaker::BackLeft,
            AudioSpeaker::BackRight,
            AudioSpeaker::SideLeft,
            AudioSpeaker::SideRight,
        ])
    }
    pub fn surround_7_1_4() -> Self {
        Self::standard(&[
            AudioSpeaker::FrontLeft,
            AudioSpeaker::FrontRight,
            AudioSpeaker::FrontCenter,
            AudioSpeaker::LowFrequency,
            AudioSpeaker::BackLeft,
            AudioSpeaker::BackRight,
            AudioSpeaker::SideLeft,
            AudioSpeaker::SideRight,
            AudioSpeaker::TopFrontLeft,
            AudioSpeaker::TopFrontRight,
            AudioSpeaker::TopBackLeft,
            AudioSpeaker::TopBackRight,
        ])
    }

    pub fn for_channels(channels: u16) -> Result<Self, AudioError> {
        match channels {
            1 => Ok(Self::mono()),
            2 => Ok(Self::stereo()),
            _ => Self::discrete(channels),
        }
    }

    pub fn from_wave_mask(mask: u32, channels: u16) -> Result<Self, AudioError> {
        if mask == 0 {
            return Self::for_channels(channels);
        }
        if mask >> AudioSpeaker::ALL.len() != 0 || mask.count_ones() != u32::from(channels) {
            return Err(invalid("WAVE speaker mask must name exactly the declared channels"));
        }
        let mut speakers = Vec::with_capacity(usize::from(channels));
        speakers.extend(
            AudioSpeaker::ALL
                .into_iter()
                .filter(|speaker| mask & (1 << *speaker as u8) != 0),
        );
        Self::new(speakers)
    }

    /// WAVE masks require ascending speaker-bit order; a reordered layout has no mask.
    pub fn wave_mask(&self) -> Option<u32> {
        let speakers = self.speakers()?;
        if speakers.windows(2).any(|pair| pair[0] as u8 >= pair[1] as u8) {
            return None;
        }
        Some(speakers.iter().fold(0, |mask, speaker| mask | (1 << *speaker as u8)))
    }

    fn standard(speakers: &[AudioSpeaker]) -> Self {
        Self(LayoutData::Speakers {
            speakers: speakers.to_vec(),
        })
    }
}

/// Channel operations shared by the internal audio crates.
pub trait SpeakerLayoutInternal {
    fn stereo_pair(&self) -> Option<[usize; 2]>;
}

impl SpeakerLayoutInternal for AudioSpeakerLayout {
    fn stereo_pair(&self) -> Option<[usize; 2]> {
        let speakers = self.speakers()?;
        if speakers.len() != 2 {
            return None;
        }
        Some([
            speakers
                .iter()
                .position(|speaker| *speaker == AudioSpeaker::FrontLeft)?,
            speakers
                .iter()
                .position(|speaker| *speaker == AudioSpeaker::FrontRight)?,
        ])
    }
}

pub fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "channel layout",
        reason,
    }
}

#[cfg(test)]
#[path = "tests/channels.rs"]
mod tests;
