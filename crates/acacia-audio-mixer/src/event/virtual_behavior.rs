use serde::{Deserialize, Serialize};

use acacia_audio_core::AudioError;

/// What a voice does while it holds no physical slot, and where it resumes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VirtualBehavior {
    /// Keep rendering position in step with the clock.
    #[default]
    Continue,
    /// Stop the voice for good.
    Kill,
    /// Resume from the clip's start.
    PlayFromBeginning,
    /// Resume from where the clip would be, had it kept playing.
    PlayFromElapsed,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VirtualSettings {
    pub behavior: VirtualBehavior,
    /// Voices quieter than this are virtual even when physical slots are spare.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume_threshold_db: Option<f32>,
}

impl VirtualSettings {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

pub trait VirtualSettingsInternal: Sized {
    fn validate(&self) -> Result<(), AudioError>;
}

impl VirtualSettingsInternal for VirtualSettings {
    fn validate(&self) -> Result<(), AudioError> {
        if self.volume_threshold_db.is_some_and(|db| !db.is_finite()) {
            return Err(AudioError::InvalidEvent(
                "volume_threshold_db: must be finite".into(),
            ));
        }
        Ok(())
    }
}
