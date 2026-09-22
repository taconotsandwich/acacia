use serde::{Deserialize, Serialize};

use crate::TestCommand;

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
    pub fn validate(&self) -> Result<(), String> {
        validate_clock(self.frame_delta_secs, self.fixed_delta_secs)?;
        if self.duration_frames == 0 {
            return Err("input recording duration must be positive".into());
        }
        let mut previous = 0;
        for entry in &self.commands {
            if entry.frame < previous || entry.frame >= self.duration_frames {
                return Err("recorded input offsets must be ordered and precede the final application frame".into());
            }
            validate_input(&entry.command)?;
            previous = entry.frame;
        }
        Ok(())
    }

    pub fn validate_clock(
        &self,
        frame_delta_secs: f32,
        fixed_delta_secs: f32,
    ) -> Result<(), String> {
        self.validate()?;
        validate_clock(frame_delta_secs, fixed_delta_secs)?;
        if self.frame_delta_secs != frame_delta_secs || self.fixed_delta_secs != fixed_delta_secs {
            return Err("input recording clock does not match the live frame/fixed clock".into());
        }
        Ok(())
    }

    pub fn to_json(&self) -> Result<String, String> {
        self.validate()?;
        serde_json::to_string(self).map_err(|error| error.to_string())
    }

    pub fn from_json(json: &str) -> Result<Self, String> {
        let recording: Self = serde_json::from_str(json).map_err(|error| error.to_string())?;
        recording.validate()?;
        Ok(recording)
    }
}

pub(crate) fn validate_clock(frame_delta_secs: f32, fixed_delta_secs: f32) -> Result<(), String> {
    if !frame_delta_secs.is_finite()
        || frame_delta_secs <= 0.0
        || !fixed_delta_secs.is_finite()
        || fixed_delta_secs <= 0.0
    {
        return Err("input recording requires positive resolved frame/fixed clock deltas in a live engine frame".into());
    }
    Ok(())
}

fn validate_input(command: &TestCommand) -> Result<(), String> {
    let valid = match command {
        TestCommand::Press { key, .. } | TestCommand::Release { key, .. } => !key.is_empty(),
        TestCommand::PressMouse { button, .. } | TestCommand::ReleaseMouse { button, .. } => {
            !button.is_empty()
        }
        TestCommand::MovePointer { x, y, .. } | TestCommand::Scroll { x, y, .. } => {
            x.is_finite() && y.is_finite()
        }
        TestCommand::SetGamepadAxis { value, .. } => {
            value.is_finite() && (-1.0..=1.0).contains(value)
        }
        TestCommand::TypeText { .. }
        | TestCommand::SetGamepadButton { .. }
        | TestCommand::ReleaseAll => true,
        _ => false,
    };
    valid
        .then_some(())
        .ok_or_else(|| "recordings contain only valid input commands".into())
}

#[cfg(test)]
#[path = "tests/recording/mod.rs"]
mod tests;
