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
        TestCommand::Press { key } | TestCommand::Release { key } => !key.is_empty(),
        TestCommand::PressMouse { button } | TestCommand::ReleaseMouse { button } => {
            !button.is_empty()
        }
        TestCommand::MovePointer { x, y } | TestCommand::Scroll { x, y } => {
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
mod tests {
    use super::*;

    #[test]
    fn portable_recording_roundtrips_and_requires_the_exact_resolved_clock() {
        let json = r#"{"frame_delta_secs":0.016666668,"fixed_delta_secs":0.02,"duration_frames":3,"commands":[{"frame":0,"command":{"op":"press","key":"Space"}},{"frame":2,"command":{"op":"release_all"}}]}"#;
        let recording = InputRecording::from_json(json).unwrap();
        assert_eq!(
            InputRecording::from_json(&recording.to_json().unwrap()).unwrap(),
            recording
        );
        assert!(recording.validate_clock(1.0 / 60.0, 0.02).is_ok());
        assert!(recording.validate_clock(1.0 / 60.0, 0.03).is_err());
        assert!(recording.validate_clock(0.0, 0.02).is_err());
    }

    #[test]
    fn invalid_offsets_and_non_input_commands_are_rejected_before_replay() {
        let mut recording = InputRecording {
            frame_delta_secs: 0.02,
            fixed_delta_secs: 0.02,
            duration_frames: 2,
            commands: vec![RecordedInput {
                frame: 2,
                command: TestCommand::ReleaseAll,
            }],
        };
        assert!(recording.validate().is_err());
        recording.commands[0].frame = 0;
        recording.commands[0].command = TestCommand::AttachText {
            name: "not input".into(),
            text: "".into(),
        };
        assert!(recording.validate().is_err());
        recording.commands = vec![
            RecordedInput {
                frame: 1,
                command: TestCommand::ReleaseAll,
            },
            RecordedInput {
                frame: 0,
                command: TestCommand::ReleaseAll,
            },
        ];
        assert!(recording.validate().is_err());
    }

    #[test]
    fn recording_import_rejects_invalid_input_values_and_preserves_same_frame_order() {
        let mut recording = InputRecording {
            frame_delta_secs: 0.02,
            fixed_delta_secs: 0.01,
            duration_frames: 1,
            commands: Vec::new(),
        };
        for command in [
            TestCommand::Press { key: String::new() },
            TestCommand::ReleaseMouse {
                button: String::new(),
            },
            TestCommand::MovePointer {
                x: f32::NAN,
                y: 0.0,
            },
            TestCommand::Scroll {
                x: 0.0,
                y: f32::INFINITY,
            },
            TestCommand::SetGamepadAxis {
                device: 1,
                axis: 2,
                value: 1.1,
            },
        ] {
            recording.commands = vec![RecordedInput { frame: 0, command }];
            assert!(recording.to_json().is_err());
        }
        recording.commands = vec![
            RecordedInput {
                frame: 0,
                command: TestCommand::Press {
                    key: "Space".into(),
                },
            },
            RecordedInput {
                frame: 0,
                command: TestCommand::ReleaseAll,
            },
        ];
        let json = recording.to_json().unwrap();
        assert_eq!(
            InputRecording::from_json(&json).unwrap().commands,
            recording.commands
        );
        assert!(InputRecording::from_json(
            &json.replace("\"duration_frames\":1", "\"duration_frames\":0")
        )
        .is_err());
        assert!(InputRecording::from_json(&json.replace(
            "\"duration_frames\":1",
            "\"duration_frames\":1,\"unknown\":0"
        ))
        .is_err());
    }
}
