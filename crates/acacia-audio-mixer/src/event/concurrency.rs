use acacia_audio_clock::AudioFade;
use acacia_audio_core::AudioError;
use acacia_audio_core::engine::Validate;
use serde::{Deserialize, Serialize};
pub const MAX_CONCURRENCY_GROUPS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum AudioConcurrencyRule {
    PreventNew,
    StopOldest,
    StopFarthestThenPreventNew,
    StopFarthestThenOldest,
    StopLowestPriority,
    /// Compare playback volume, including inherited parent volume for events.
    StopQuietest,
    StopLowestPriorityThenPreventNew,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioConcurrencySettings {
    pub max_count: u32,
    pub rule: AudioConcurrencyRule,
    pub limit_to_owner: bool,
    pub retrigger_seconds: f32,
    pub steal_fade: AudioFade,
    pub ducking: super::AudioConcurrencyDucking,
}

impl Validate for AudioConcurrencySettings {
    fn validate(&self) -> Result<(), AudioError> {
        if self.max_count == 0 || self.max_count > 4096 {
            return Err(refused("concurrency count must be between 1 and 4096"));
        }
        if !self.retrigger_seconds.is_finite() || self.retrigger_seconds < 0.0 {
            return Err(refused("concurrency retrigger time must be finite and non-negative"));
        }
        self.steal_fade.validate()?;
        self.ducking.validate()
    }
}

impl Default for AudioConcurrencySettings {
    fn default() -> Self {
        Self {
            max_count: 1,
            rule: AudioConcurrencyRule::PreventNew,
            limit_to_owner: false,
            retrigger_seconds: 0.0,
            steal_fade: AudioFade::IMMEDIATE,
            ducking: Default::default(),
        }
    }
}

pub fn validate_group(name: &str, settings: AudioConcurrencySettings) -> Result<(), AudioError> {
    validate_name(name)?;
    settings.validate()
}

pub fn validate_name(name: &str) -> Result<(), AudioError> {
    if name.trim().is_empty() || name.len() > 256 {
        Err(refused("concurrency names need 1 to 256 UTF-8 bytes"))
    } else {
        Ok(())
    }
}

/// A bad setting or name in a call on a concurrency group.
pub fn refused(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "concurrency",
        reason,
    }
}

pub fn invalid(message: &str) -> AudioError {
    AudioError::InvalidEvent(message.into())
}
