use super::*;
use crate::TestCommand;

#[test]
fn managed_image_commands_preserve_tolerance_and_authored_source() {
    let command: TestCommand = serde_json::from_value(serde_json::json!({
        "op": "capture_frame", "name": "camera", "source": {"file": "CameraCase.cs", "line": 12},
        "compare": {"channel_delta": 2, "changed_pixel_ratio": 0.01},
    }))
    .unwrap();
    let TestCommand::CaptureFrame {
        name,
        compare: Some(tolerance),
        source: Some(source),
    } = command
    else {
        panic!("capture command lost its comparison metadata");
    };
    assert_eq!(name, "camera");
    assert_eq!(tolerance.channel_delta, 2);
    assert_eq!(tolerance.changed_pixel_ratio, 0.01);
    assert_eq!(source.file, "CameraCase.cs");
    assert_eq!(source.line, 12);
    tolerance.validate().unwrap();
    let command: TestCommand =
        serde_json::from_value(serde_json::json!({"op": "capture_frame", "name": "only"})).unwrap();
    assert!(matches!(
        command,
        TestCommand::CaptureFrame {
            compare: None,
            source: None,
            ..
        }
    ));
}

#[test]
fn comparison_limits_reject_invalid_ratios_and_unrecognized_fields() {
    for ratio in [f64::NAN, f64::INFINITY, -0.01, 1.01] {
        assert!(matches!(
            ImageTolerance {
                changed_pixel_ratio: ratio,
                ..Default::default()
            }
            .validate(),
            Err(ImageToleranceError::InvalidChangedPixelRatio { .. })
        ));
    }
    for ratio in [0.0, 1.0] {
        ImageTolerance {
            changed_pixel_ratio: ratio,
            ..Default::default()
        }
        .validate()
        .unwrap();
    }
    assert!(serde_json::from_str::<ImageTolerance>(r#"{"pixel_delta":2}"#).is_err());
}
