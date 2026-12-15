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
    assert!(matches!(
        recording.validate_clock(1.0 / 60.0, 0.03),
        Err(InputRecordingError::ClockMismatch { .. })
    ));
    assert!(matches!(
        recording.validate_clock(0.0, 0.02),
        Err(InputRecordingError::InvalidClock { .. })
    ));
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
    assert!(matches!(
        recording.validate(),
        Err(InputRecordingError::OutOfOrderOrOutOfRange { frame: 2, .. })
    ));
    recording.commands[0].frame = 0;
    recording.commands[0].command = TestCommand::AttachText {
        name: "not input".into(),
        text: "".into(),
    };
    assert!(matches!(
        recording.validate(),
        Err(InputRecordingError::InvalidCommand)
    ));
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
    assert!(matches!(
        recording.validate(),
        Err(InputRecordingError::OutOfOrderOrOutOfRange {
            frame: 0,
            previous_frame: 1,
            ..
        })
    ));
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
        TestCommand::Press {
            window: 0,
            key: String::new(),
        },
        TestCommand::ReleaseMouse {
            window: 0,
            button: String::new(),
        },
        TestCommand::MovePointer {
            window: 0,
            x: f32::NAN,
            y: 0.0,
        },
        TestCommand::Scroll {
            window: 0,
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
        assert!(matches!(
            recording.to_json(),
            Err(InputRecordingError::InvalidCommand)
        ));
    }
    recording.commands = vec![
        RecordedInput {
            frame: 0,
            command: TestCommand::Press {
                window: 0,
                key: "Space".into(),
            },
        },
        RecordedInput {
            frame: 0,
            command: TestCommand::ReleaseAll,
        },
    ];
    let json = recording.to_json().unwrap();
    assert_eq!(InputRecording::from_json(&json).unwrap().commands, recording.commands);
    assert!(matches!(
        InputRecording::from_json(&json.replace("\"duration_frames\":1", "\"duration_frames\":0")),
        Err(InputRecordingError::ZeroDuration)
    ));
    assert!(matches!(
        InputRecording::from_json(&json.replace("\"duration_frames\":1", "\"duration_frames\":1,\"unknown\":0")),
        Err(InputRecordingError::Json(_))
    ));
}
