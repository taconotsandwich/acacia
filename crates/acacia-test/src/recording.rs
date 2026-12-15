use std::fmt;

use serde::{Deserialize, Serialize};

use crate::TestCommand;

#[derive(Debug)]
pub enum InputRecordingError {
    InvalidClock {
        frame_delta_secs: f32,
        fixed_delta_secs: f32,
    },
    ZeroDuration,
    OutOfOrderOrOutOfRange {
        frame: u64,
        previous_frame: u64,
        duration_frames: u64,
    },
    InvalidCommand,
    ClockMismatch {
        recording_frame_delta_secs: f32,
        recording_fixed_delta_secs: f32,
        live_frame_delta_secs: f32,
        live_fixed_delta_secs: f32,
    },
    Json(serde_json::Error),
}

impl fmt::Display for InputRecordingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidClock { .. } => f.write_str(
                "input recording requires positive resolved frame/fixed clock deltas in a live engine frame",
            ),
            Self::ZeroDuration => f.write_str("input recording duration must be positive"),
            Self::OutOfOrderOrOutOfRange { .. } => {
                f.write_str("recorded input offsets must be ordered and precede the final application frame")
            }
            Self::InvalidCommand => f.write_str("recordings contain only valid input commands"),
            Self::ClockMismatch { .. } => {
                f.write_str("input recording clock does not match the live frame/fixed clock")
            }
            Self::Json(source) => fmt::Display::fmt(source, f),
        }
    }
}

impl std::error::Error for InputRecordingError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(source) => Some(source),
            Self::InvalidClock { .. }
            | Self::ZeroDuration
            | Self::OutOfOrderOrOutOfRange { .. }
            | Self::InvalidCommand
            | Self::ClockMismatch { .. } => None,
        }
    }
}

impl From<serde_json::Error> for InputRecordingError {
    fn from(source: serde_json::Error) -> Self {
        Self::Json(source)
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RecordedInput {
    pub frame: u64,
    pub command: TestCommand,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct InputRecording {
    pub frame_delta_secs: f32,
    pub fixed_delta_secs: f32,
    pub duration_frames: u64,
    pub commands: Vec<RecordedInput>,
}

impl InputRecording {
    pub fn validate(&self) -> Result<(), InputRecordingError> {
        validate_clock(self.frame_delta_secs, self.fixed_delta_secs)?;
        if self.duration_frames == 0 {
            return Err(InputRecordingError::ZeroDuration);
        }
        let mut previous = 0;
        for entry in &self.commands {
            if entry.frame < previous || entry.frame >= self.duration_frames {
                return Err(InputRecordingError::OutOfOrderOrOutOfRange {
                    frame: entry.frame,
                    previous_frame: previous,
                    duration_frames: self.duration_frames,
                });
            }
            validate_input(&entry.command)?;
            previous = entry.frame;
        }
        Ok(())
    }

    pub fn validate_clock(&self, frame_delta_secs: f32, fixed_delta_secs: f32) -> Result<(), InputRecordingError> {
        self.validate()?;
        validate_clock(frame_delta_secs, fixed_delta_secs)?;
        if self.frame_delta_secs != frame_delta_secs || self.fixed_delta_secs != fixed_delta_secs {
            return Err(InputRecordingError::ClockMismatch {
                recording_frame_delta_secs: self.frame_delta_secs,
                recording_fixed_delta_secs: self.fixed_delta_secs,
                live_frame_delta_secs: frame_delta_secs,
                live_fixed_delta_secs: fixed_delta_secs,
            });
        }
        Ok(())
    }

    pub fn to_json(&self) -> Result<String, InputRecordingError> {
        self.validate()?;
        Ok(serde_json::to_string(self)?)
    }

    pub fn from_json(json: &str) -> Result<Self, InputRecordingError> {
        let recording: Self = serde_json::from_str(json)?;
        recording.validate()?;
        Ok(recording)
    }
}

pub(crate) fn validate_clock(frame_delta_secs: f32, fixed_delta_secs: f32) -> Result<(), InputRecordingError> {
    if !frame_delta_secs.is_finite()
        || frame_delta_secs <= 0.0
        || !fixed_delta_secs.is_finite()
        || fixed_delta_secs <= 0.0
    {
        return Err(InputRecordingError::InvalidClock {
            frame_delta_secs,
            fixed_delta_secs,
        });
    }
    Ok(())
}

fn validate_input(command: &TestCommand) -> Result<(), InputRecordingError> {
    let valid = match command {
        TestCommand::Press { key, .. } | TestCommand::Release { key, .. } => !key.is_empty(),
        TestCommand::PressMouse { button, .. } | TestCommand::ReleaseMouse { button, .. } => !button.is_empty(),
        TestCommand::MovePointer { x, y, .. } | TestCommand::Scroll { x, y, .. } => x.is_finite() && y.is_finite(),
        TestCommand::SetGamepadAxis { value, .. } => value.is_finite() && (-1.0..=1.0).contains(value),
        TestCommand::TypeText { .. } | TestCommand::SetGamepadButton { .. } | TestCommand::ReleaseAll => true,
        _ => false,
    };
    valid.then_some(()).ok_or(InputRecordingError::InvalidCommand)
}

#[cfg(test)]
#[path = "tests/recording/mod.rs"]
mod tests;
