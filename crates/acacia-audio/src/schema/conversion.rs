use acacia_binary::Value;
use acacia_core::{Asset, Resource};
use serde::{Deserialize, Serialize};

use super::{invalid, non_empty, unit_range};
use crate::event::nested_field;
use crate::{AudioCodec, AudioError};

/// The rates an MPEG audio frame header can name.
const MP3_SAMPLE_RATES: [u32; 9] = [
    8_000, 11_025, 12_000, 16_000, 22_050, 24_000, 32_000, 44_100, 48_000,
];
/// QOA frame headers hold a channel count the decoder caps here, and the FLAC
/// format holds no more.
const MAX_QOA_FLAC_CHANNELS: u16 = 8;
/// QOA frame headers hold the rate in 24 bits.
const MAX_QOA_SAMPLE_RATE: u32 = (1 << 24) - 1;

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
            codec: AudioCodec::Opus,
            channels: None,
            sample_rate: None,
            quality: default_quality(),
        }
    }
}

impl AudioConversionSettings {
    /// The rates Opus encodes. It always decodes at 48 kHz, whichever it encoded.
    pub const OPUS_SAMPLE_RATES: [u32; 5] = [8_000, 12_000, 16_000, 24_000, 48_000];

    /// Whether the importer can encode this codec at these channels and this
    /// rate. Vorbis clips still decode; no acceptable encoder writes them.
    pub fn validate(&self) -> Result<(), AudioError> {
        unit_range("quality", self.quality)?;
        if self.codec == AudioCodec::Vorbis {
            return Err(invalid("codec: vorbis has no encoder, use opus"));
        }
        if let Some(channels) = self.channels {
            if channels == 0 || usize::from(channels) > crate::MAX_AUDIO_CHANNELS {
                return Err(invalid(format!(
                    "channels: {channels} must be between 1 and {}",
                    crate::MAX_AUDIO_CHANNELS
                )));
            }
            match self.codec {
                AudioCodec::Mp3 if channels > 2 => {
                    return Err(invalid("channels: mp3 holds at most two channels"));
                }
                AudioCodec::Opus if channels > 2 => {
                    return Err(invalid("channels: opus holds at most two channels"));
                }
                AudioCodec::Flac | AudioCodec::Qoa if channels > MAX_QOA_FLAC_CHANNELS => {
                    return Err(invalid(format!(
                        "channels: {:?} holds at most {MAX_QOA_FLAC_CHANNELS} channels",
                        self.codec
                    )));
                }
                _ => {}
            }
        }
        match (self.codec, self.sample_rate) {
            (_, Some(0)) => Err(invalid("sample_rate: must be nonzero")),
            (AudioCodec::Opus, Some(rate)) if !Self::OPUS_SAMPLE_RATES.contains(&rate) => {
                Err(invalid(format!(
                    "sample_rate: opus cannot encode {rate} Hz, only {:?}",
                    Self::OPUS_SAMPLE_RATES
                )))
            }
            (AudioCodec::Mp3, Some(rate)) if !MP3_SAMPLE_RATES.contains(&rate) => Err(invalid(
                format!("sample_rate: mp3 cannot encode {rate} Hz, only {MP3_SAMPLE_RATES:?}"),
            )),
            (AudioCodec::Qoa, Some(rate)) if rate > MAX_QOA_SAMPLE_RATE => Err(invalid(format!(
                "sample_rate: qoa holds at most {MAX_QOA_SAMPLE_RATE} Hz, not {rate}"
            ))),
            _ => Ok(()),
        }
    }
}

/// The build targets a profile can override: the platforms the importer
/// encodes clips for. An override that names anything else never applies.
pub const CONVERSION_TARGETS: [&str; 10] = [
    "windows", "linux", "steamos", "fedora", "ubuntu", "macos", "android", "ios", "ios-sim", "web",
];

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

    /// The settings a build target encodes with: its override, else the profile's.
    pub fn settings_for(&self, target: &str) -> &AudioConversionSettings {
        self.targets
            .iter()
            .find(|override_| override_.target == target)
            .map_or(&self.settings, |override_| &override_.settings)
    }

    pub fn validate(&self) -> Result<(), AudioError> {
        non_empty("name", &self.name)?;
        nested_field("settings", self.settings.validate())?;
        for (index, target) in self.targets.iter().enumerate() {
            non_empty(&format!("targets[{index}].target"), &target.target)?;
            if !CONVERSION_TARGETS.contains(&target.target.as_str()) {
                return Err(invalid(format!(
                    "targets[{index}].target: '{}' is not a build target: use {}",
                    target.target,
                    CONVERSION_TARGETS.join(", ")
                )));
            }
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
