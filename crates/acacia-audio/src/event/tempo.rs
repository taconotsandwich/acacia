use serde::{Deserialize, Serialize};

use crate::AudioError;

/// A musical grid local to one event, separate from the shared `TempoMap`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TimelineTempo {
    pub bpm: f64,
    pub beats_per_bar: u8,
    pub beat_unit: u8,
    /// Seconds from the clip start to the first beat.
    pub offset_seconds: f64,
}

impl Default for TimelineTempo {
    fn default() -> Self {
        Self {
            bpm: 120.0,
            beats_per_bar: 4,
            beat_unit: 4,
            offset_seconds: 0.0,
        }
    }
}

impl TimelineTempo {
    pub(super) fn validate(&self) -> Result<(), AudioError> {
        if !(self.bpm.is_finite() && self.bpm > 0.0) {
            return Err(AudioError::InvalidEvent(format!(
                "bpm: {} must be finite and positive",
                self.bpm
            )));
        }
        if self.beats_per_bar == 0 || self.beat_unit == 0 {
            return Err(AudioError::InvalidEvent(
                "beats_per_bar: the signature must be nonzero".into(),
            ));
        }
        if !(self.offset_seconds.is_finite() && self.offset_seconds >= 0.0) {
            return Err(AudioError::InvalidEvent(format!(
                "offset_seconds: {} must be finite and non-negative",
                self.offset_seconds
            )));
        }
        Ok(())
    }
}

/// Where a music segment is entered and left. Transitions into the event land
/// on the entry cue, and exit-synced transitions leave on the exit cue.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SegmentCues {
    pub entry_seconds: f64,
    /// The end of the clip when absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_seconds: Option<f64>,
}

impl SegmentCues {
    pub(super) fn validate(&self) -> Result<(), AudioError> {
        if !(self.entry_seconds.is_finite() && self.entry_seconds >= 0.0) {
            return Err(AudioError::InvalidEvent(format!(
                "entry_seconds: {} must be finite and non-negative",
                self.entry_seconds
            )));
        }
        if self
            .exit_seconds
            .is_some_and(|exit| !exit.is_finite() || exit <= self.entry_seconds)
        {
            return Err(AudioError::InvalidEvent(
                "exit_seconds: must be finite and after the entry cue".into(),
            ));
        }
        Ok(())
    }
}
