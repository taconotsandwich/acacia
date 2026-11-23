use acacia_audio_mixer::clock::scheduling::QuantizationInternal;
use serde::{Deserialize, Serialize};

use acacia_audio_core::AudioError;
use acacia_audio_mixer::clock::Quantization;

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
    /// Clip seconds between grid lines. None for `Immediate`, which has no grid.
    pub fn line_seconds(
        &self,
        quantization: Quantization,
        ticks_per_quarter_note: u16,
    ) -> Option<f64> {
        let (numerator, denominator) = quantization
            .grid_ratio((self.beats_per_bar, self.beat_unit), ticks_per_quarter_note)?;
        Some(60.0 / self.bpm * f64::from(numerator) / f64::from(denominator))
    }

    /// The first grid line at or after `seconds` of the clip. The grid starts at
    /// `offset_seconds` and has no lines before it.
    pub fn next_line_seconds(
        &self,
        seconds: f64,
        quantization: Quantization,
        ticks_per_quarter_note: u16,
    ) -> Option<f64> {
        let line = self.line_seconds(quantization, ticks_per_quarter_note)?;
        let index = ((seconds - self.offset_seconds) / line - 1e-9)
            .ceil()
            .max(0.0);
        Some(self.offset_seconds + index * line)
    }
    test_access! {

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
    test_access! {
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
}
