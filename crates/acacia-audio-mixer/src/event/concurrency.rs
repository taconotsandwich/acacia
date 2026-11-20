use crate::Fade;
use acacia_audio_core::AudioError;
use serde::{Deserialize, Serialize};
pub const MAX_CONCURRENCY_GROUPS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum ConcurrencyRule {
    PreventNew,
    StopOldest,
    StopFarthestThenPreventNew,
    StopFarthestThenOldest,
    StopLowestPriority,
    /// Compare playback volume, including inherited parent volume for events.
    StopQuietest,
    StopLowestPriorityThenPreventNew,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ConcurrencyOptions {
    pub groups: Vec<String>,
    pub owner: u64,
    /// Exclude this voice from group and engine-capacity stealing. It still
    /// counts toward limits, may become virtual, and can be stopped explicitly.
    pub protected: bool,
}

impl ConcurrencyOptions {
    pub fn validate(&self) -> Result<(), AudioError> {
        if self.groups.len() > 8 {
            return Err(invalid("at most eight concurrency groups are supported"));
        }
        for (index, name) in self.groups.iter().enumerate() {
            validate_name(name)?;
            if self.groups[..index].contains(name) {
                return Err(invalid("duplicate concurrency group"));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConcurrencySettings {
    pub max_count: u32,
    pub rule: ConcurrencyRule,
    pub limit_to_owner: bool,
    pub retrigger_seconds: f32,
    pub steal_fade: Fade,
    pub ducking: super::ConcurrencyDucking,
}

impl ConcurrencySettings {
    pub fn validate(self) -> Result<(), AudioError> {
        if self.max_count == 0 || self.max_count > 4096 {
            return Err(invalid("concurrency count must be between 1 and 4096"));
        }
        if !self.retrigger_seconds.is_finite() || self.retrigger_seconds < 0.0 {
            return Err(invalid(
                "concurrency retrigger time must be finite and non-negative",
            ));
        }
        self.steal_fade.validate()?;
        self.ducking.validate()
    }
}

impl Default for ConcurrencySettings {
    fn default() -> Self {
        Self {
            max_count: 1,
            rule: ConcurrencyRule::PreventNew,
            limit_to_owner: false,
            retrigger_seconds: 0.0,
            steal_fade: Fade::NONE,
            ducking: Default::default(),
        }
    }
}

pub fn validate_group(name: &str, settings: ConcurrencySettings) -> Result<(), AudioError> {
    validate_name(name)?;
    settings.validate()
}

pub fn validate_name(name: &str) -> Result<(), AudioError> {
    if name.trim().is_empty() || name.len() > 256 {
        Err(invalid("concurrency names need 1 to 256 UTF-8 bytes"))
    } else {
        Ok(())
    }
}

pub fn invalid(message: &str) -> AudioError {
    AudioError::InvalidEvent(message.into())
}
