use acacia_binary::Value;
use acacia_core::{Asset, Resource};
use serde::{Deserialize, Serialize};

use super::{invalid, non_empty, unit_range};
use crate::event::nested_field;
use crate::{AudioCodec, AudioError};

const OPUS_SAMPLE_RATES: [u32; 5] = [8_000, 12_000, 16_000, 24_000, 48_000];

/// How one import encodes its clip. Absent channels and rates keep the source's.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AudioConversionSettings {
    pub codec: AudioCodec,
    #[serde(default)]
    pub channels: Option<u16>,
    #[serde(default)]
    pub sample_rate: Option<u32>,
    /// From 0 for the smallest output to 1 for the best. Lossless codecs ignore it.
    #[serde(default = "default_quality")]
    pub quality: f32,
}

fn default_quality() -> f32 {
    0.5
}

impl Default for AudioConversionSettings {
    fn default() -> Self {
        Self {
            codec: AudioCodec::Vorbis,
            channels: None,
            sample_rate: None,
            quality: default_quality(),
        }
    }
}

impl AudioConversionSettings {
    fn validate(&self) -> Result<(), AudioError> {
        unit_range("quality", self.quality)?;
        if let Some(channels) = self.channels {
            if channels == 0 || usize::from(channels) > crate::MAX_AUDIO_CHANNELS {
                return Err(invalid(format!(
                    "channels: {channels} must be between 1 and {}",
                    crate::MAX_AUDIO_CHANNELS
                )));
            }
            if self.codec == AudioCodec::Mp3 && channels > 2 {
                return Err(invalid("channels: mp3 holds at most two channels"));
            }
        }
        match self.sample_rate {
            Some(0) => Err(invalid("sample_rate: must be nonzero")),
            Some(rate) if self.codec == AudioCodec::Opus && !OPUS_SAMPLE_RATES.contains(&rate) => {
                Err(invalid(format!(
                    "sample_rate: opus cannot encode {rate} Hz, only {OPUS_SAMPLE_RATES:?}"
                )))
            }
            Some(_) | None => Ok(()),
        }
    }
}

/// The settings a named build target uses instead of the profile's own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioConversionTarget {
    pub target: String,
    pub settings: AudioConversionSettings,
}

/// Reusable import settings that clips refer to by asset path.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioConversionProfile {
    pub name: String,
    pub settings: AudioConversionSettings,
    #[serde(default)]
    pub targets: Vec<AudioConversionTarget>,
}

impl Resource for AudioConversionProfile {}

impl Asset for AudioConversionProfile {
    const TYPE_NAME: &'static str = "acacia.audio.audioconversionprofile";
}

impl AudioConversionProfile {
    /// Decode the binary value form and validate it.
    pub fn from_value(value: Value) -> Result<Self, AudioError> {
        let profile: Self =
            acacia_binary::from_value(value).map_err(|error| invalid(error.to_string()))?;
        profile.validate()?;
        Ok(profile)
    }

    /// Fails while the import pipeline cannot apply conversion profiles.
    pub fn require_runtime_support() -> Result<(), AudioError> {
        crate::event::gate::delivery::conversion_profiles()
    }

    pub fn validate(&self) -> Result<(), AudioError> {
        non_empty("name", &self.name)?;
        nested_field("settings", self.settings.validate())?;
        for (index, target) in self.targets.iter().enumerate() {
            non_empty(&format!("targets[{index}].target"), &target.target)?;
            if self.targets[..index]
                .iter()
                .any(|other| other.target == target.target)
            {
                return Err(invalid(format!(
                    "targets[{index}].target: duplicate target '{}'",
                    target.target
                )));
            }
            nested_field(
                &format!("targets[{index}].settings"),
                target.settings.validate(),
            )?;
        }
        Ok(())
    }
}
