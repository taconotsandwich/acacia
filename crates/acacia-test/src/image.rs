use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ImageTolerance {
    pub channel_delta: u8,
    pub changed_pixel_ratio: f64,
}

impl ImageTolerance {
    pub fn validate(self) -> Result<(), String> {
        if !self.changed_pixel_ratio.is_finite() || !(0.0..=1.0).contains(&self.changed_pixel_ratio)
        {
            return Err("changed pixel ratio must be finite and between zero and one".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TestCommand;

    #[test]
    fn managed_image_commands_preserve_tolerance_and_authored_source() {
        let command: TestCommand = serde_json::from_value(serde_json::json!({
            "op": "capture_frame", "name": "camera", "source": {"file": "CameraCase.cs", "line": 12},
            "compare": {"channel_delta": 2, "changed_pixel_ratio": 0.01},
        })).unwrap();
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
            serde_json::from_value(serde_json::json!({"op": "capture_frame", "name": "only"}))
                .unwrap();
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
            assert!(ImageTolerance {
                changed_pixel_ratio: ratio,
                ..Default::default()
            }
            .validate()
            .is_err());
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
}
