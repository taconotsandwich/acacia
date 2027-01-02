use acacia_audio_clock::AudioFade;
use acacia_audio_core::AudioError;
use acacia_audio_core::engine::Validate;
use serde::{Deserialize, Serialize};
pub const MAX_CONCURRENCY_GROUPS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
#[non_exhaustive]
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
#[non_exhaustive]
pub struct AudioConcurrencySettings {
    pub max_count: u32,
    pub rule: AudioConcurrencyRule,
    pub limit_to_owner: bool,
    pub retrigger_seconds: f32,
    pub steal_fade: AudioFade,
    pub ducking: super::AudioConcurrencyDucking,
}

impl AudioConcurrencySettings {
    /// Replaces [`Self::max_count`].
    pub fn with_max_count(mut self, max_count: u32) -> Self {
        self.max_count = max_count;
        self
    }

    /// Replaces [`Self::rule`].
    pub fn with_rule(mut self, rule: AudioConcurrencyRule) -> Self {
        self.rule = rule;
        self
    }

    /// Replaces [`Self::limit_to_owner`].
    pub fn with_limit_to_owner(mut self, limit_to_owner: bool) -> Self {
        self.limit_to_owner = limit_to_owner;
        self
    }

    /// Replaces [`Self::retrigger_seconds`].
    pub fn with_retrigger_seconds(mut self, retrigger_seconds: f32) -> Self {
        self.retrigger_seconds = retrigger_seconds;
        self
    }

    /// Replaces [`Self::steal_fade`].
    pub fn with_steal_fade(mut self, steal_fade: AudioFade) -> Self {
        self.steal_fade = steal_fade;
        self
    }

    /// Replaces [`Self::ducking`].
    pub fn with_ducking(mut self, ducking: super::AudioConcurrencyDucking) -> Self {
        self.ducking = ducking;
        self
    }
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
