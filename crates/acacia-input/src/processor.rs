use serde::{Deserialize, Serialize};

use crate::types::ActionValue;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Processor {
    Deadzone(f32),
    Scale(f32),
    Clamp(f32),
    Threshold(f32),
    Curve(Vec<[f32; 2]>),
    StickDeadzone { min: f32, max: f32 },
    Normalize,
    Invert,
    InvertVector2 { invert_x: bool, invert_y: bool },
    ScaleVector2 { x: f32, y: f32 },
}

impl Processor {
    pub fn apply(&self, value: ActionValue) -> ActionValue {
        match self {
            Processor::Deadzone(min) => apply_deadzone(*min, value),
            Processor::Scale(factor) => apply_scale(*factor, value),
            Processor::Clamp(max) => apply_clamp(*max, value),
            Processor::Threshold(threshold) => apply_threshold(*threshold, value),
            Processor::Curve(points) => apply_curve(points, value),
            Processor::StickDeadzone { min, max } => apply_stick_deadzone(*min, *max, value),
            Processor::Normalize => apply_normalize(value),
            Processor::Invert => apply_invert(value),
            Processor::InvertVector2 { invert_x, invert_y } => {
                apply_invert_vector2(*invert_x, *invert_y, value)
            }
            Processor::ScaleVector2 { x, y } => apply_scale_vector2(*x, *y, value),
        }
    }

    pub fn parse(s: &str) -> Result<Processor, ProcessorParseError> {
        let s = s.trim();

        match s {
            "Normalize" => return Ok(Processor::Normalize),
            "Invert" => return Ok(Processor::Invert),
            _ => {}
        }

        let paren = s
            .find('(')
            .ok_or_else(|| ProcessorParseError::UnknownProcessor(s.to_string()))?;
        let name = &s[..paren];
        let rest = s[paren + 1..].trim_end_matches(')');

        match name {
            "Deadzone" => {
                let v = rest
                    .trim()
                    .parse::<f32>()
                    .map_err(|_| ProcessorParseError::InvalidParameter(rest.to_string()))?;
                Ok(Processor::Deadzone(v))
            }
            "Scale" => {
                let v = rest
                    .trim()
                    .parse::<f32>()
                    .map_err(|_| ProcessorParseError::InvalidParameter(rest.to_string()))?;
                Ok(Processor::Scale(v))
            }
            "Clamp" => {
                let v = rest
                    .trim()
                    .parse::<f32>()
                    .map_err(|_| ProcessorParseError::InvalidParameter(rest.to_string()))?;
                Ok(Processor::Clamp(v))
            }
            "Threshold" => {
                let v = rest
                    .trim()
                    .parse::<f32>()
                    .map_err(|_| ProcessorParseError::InvalidParameter(rest.to_string()))?;
                Ok(Processor::Threshold(v))
            }
            "Curve" => {
                let mut points: Vec<[f32; 2]> = Vec::new();
                for part in rest.split(',') {
                    let part = part.trim();
                    if part.is_empty() {
                        continue;
                    }
                    let colon = part
                        .find(':')
                        .ok_or_else(|| ProcessorParseError::InvalidParameter(part.to_string()))?;
                    let x = part[..colon]
                        .trim()
                        .parse::<f32>()
                        .map_err(|_| ProcessorParseError::InvalidParameter(part.to_string()))?;
                    let y = part[colon + 1..]
                        .trim()
                        .parse::<f32>()
                        .map_err(|_| ProcessorParseError::InvalidParameter(part.to_string()))?;
                    points.push([x, y]);
                }
                Ok(Processor::Curve(points))
            }
            "StickDeadzone" => {
                let parts: Vec<&str> = rest.split(',').collect();
                if parts.len() != 2 {
                    return Err(ProcessorParseError::InvalidParameter(rest.to_string()));
                }
                let min = parts[0]
                    .trim()
                    .parse::<f32>()
                    .map_err(|_| ProcessorParseError::InvalidParameter(rest.to_string()))?;
                let max = parts[1]
                    .trim()
                    .parse::<f32>()
                    .map_err(|_| ProcessorParseError::InvalidParameter(rest.to_string()))?;
                Ok(Processor::StickDeadzone { min, max })
            }
            "InvertVector2" => {
                let parts: Vec<&str> = rest.split(',').collect();
                if parts.len() != 2 {
                    return Err(ProcessorParseError::InvalidParameter(rest.to_string()));
                }
                let invert_x = parts[0]
                    .trim()
                    .parse::<bool>()
                    .map_err(|_| ProcessorParseError::InvalidParameter(rest.to_string()))?;
                let invert_y = parts[1]
                    .trim()
                    .parse::<bool>()
                    .map_err(|_| ProcessorParseError::InvalidParameter(rest.to_string()))?;
                Ok(Processor::InvertVector2 { invert_x, invert_y })
            }
            "ScaleVector2" => {
                let parts: Vec<&str> = rest.split(',').collect();
                if parts.len() != 2 {
                    return Err(ProcessorParseError::InvalidParameter(rest.to_string()));
                }
                let x = parts[0]
                    .trim()
                    .parse::<f32>()
                    .map_err(|_| ProcessorParseError::InvalidParameter(rest.to_string()))?;
                let y = parts[1]
                    .trim()
                    .parse::<f32>()
                    .map_err(|_| ProcessorParseError::InvalidParameter(rest.to_string()))?;
                Ok(Processor::ScaleVector2 { x, y })
            }
            other => Err(ProcessorParseError::UnknownProcessor(other.to_string())),
        }
    }
}

pub fn apply_chain(processors: &[Processor], value: ActionValue) -> ActionValue {
    processors.iter().fold(value, |v, p| p.apply(v))
}

fn apply_deadzone(min: f32, value: ActionValue) -> ActionValue {
    match value {
        ActionValue::None
        | ActionValue::Bool(_)
        | ActionValue::Quaternion(_)
        | ActionValue::Pose { .. }
        | ActionValue::Custom { .. } => value,
        ActionValue::Axis(v) => {
            let abs = v.abs();
            if abs < min {
                ActionValue::Axis(0.0)
            } else {
                let remapped = v.signum() * (abs - min) / (1.0 - min);
                ActionValue::Axis(remapped)
            }
        }
        ActionValue::Vector2([x, y]) => {
            let mag = (x * x + y * y).sqrt();
            if mag < min {
                ActionValue::Vector2([0.0, 0.0])
            } else {
                let scale = (mag - min) / ((1.0 - min) * mag);
                ActionValue::Vector2([x * scale, y * scale])
            }
        }
        ActionValue::Vector3([x, y, z]) => {
            let mag = (x * x + y * y + z * z).sqrt();
            if mag < min {
                ActionValue::Vector3([0.0, 0.0, 0.0])
            } else {
                let scale = (mag - min) / ((1.0 - min) * mag);
                ActionValue::Vector3([x * scale, y * scale, z * scale])
            }
        }
    }
}

fn apply_scale(factor: f32, value: ActionValue) -> ActionValue {
    match value {
        ActionValue::None
        | ActionValue::Bool(_)
        | ActionValue::Quaternion(_)
        | ActionValue::Pose { .. }
        | ActionValue::Custom { .. } => value,
        ActionValue::Axis(v) => ActionValue::Axis(v * factor),
        ActionValue::Vector2([x, y]) => ActionValue::Vector2([x * factor, y * factor]),
        ActionValue::Vector3([x, y, z]) => {
            ActionValue::Vector3([x * factor, y * factor, z * factor])
        }
    }
}

fn apply_clamp(max: f32, value: ActionValue) -> ActionValue {
    match value {
        ActionValue::None
        | ActionValue::Bool(_)
        | ActionValue::Quaternion(_)
        | ActionValue::Pose { .. }
        | ActionValue::Custom { .. } => value,
        ActionValue::Axis(v) => ActionValue::Axis(v.clamp(-max, max)),
        ActionValue::Vector2([x, y]) => {
            let mag = (x * x + y * y).sqrt();
            if mag > max {
                let scale = max / mag;
                ActionValue::Vector2([x * scale, y * scale])
            } else {
                value
            }
        }
        ActionValue::Vector3([x, y, z]) => {
            let mag = (x * x + y * y + z * z).sqrt();
            if mag > max {
                let scale = max / mag;
                ActionValue::Vector3([x * scale, y * scale, z * scale])
            } else {
                value
            }
        }
    }
}

fn apply_threshold(threshold: f32, value: ActionValue) -> ActionValue {
    match value {
        ActionValue::None
        | ActionValue::Bool(_)
        | ActionValue::Quaternion(_)
        | ActionValue::Pose { .. }
        | ActionValue::Custom { .. } => value,
        ActionValue::Axis(v) => ActionValue::Bool(v.abs() >= threshold),
        ActionValue::Vector2([x, y]) => {
            let mag = (x * x + y * y).sqrt();
            ActionValue::Bool(mag >= threshold)
        }
        ActionValue::Vector3([x, y, z]) => {
            let mag = (x * x + y * y + z * z).sqrt();
            ActionValue::Bool(mag >= threshold)
        }
    }
}

fn apply_curve(points: &[[f32; 2]], value: ActionValue) -> ActionValue {
    match value {
        ActionValue::None
        | ActionValue::Bool(_)
        | ActionValue::Vector2(_)
        | ActionValue::Vector3(_)
        | ActionValue::Quaternion(_)
        | ActionValue::Pose { .. }
        | ActionValue::Custom { .. } => value,
        ActionValue::Axis(v) => {
            if points.is_empty() {
                return value;
            }
            if v <= points[0][0] {
                return ActionValue::Axis(points[0][1]);
            }
            let last = points[points.len() - 1];
            if v >= last[0] {
                return ActionValue::Axis(last[1]);
            }
            for window in points.windows(2) {
                let [x0, y0] = window[0];
                let [x1, y1] = window[1];
                if v >= x0 && v <= x1 {
                    let t = (v - x0) / (x1 - x0);
                    return ActionValue::Axis(y0 + t * (y1 - y0));
                }
            }
            value
        }
    }
}

fn apply_stick_deadzone(min: f32, max: f32, value: ActionValue) -> ActionValue {
    match value {
        ActionValue::None
        | ActionValue::Bool(_)
        | ActionValue::Quaternion(_)
        | ActionValue::Pose { .. }
        | ActionValue::Custom { .. } => value,
        ActionValue::Axis(v) => {
            let abs = v.abs();
            if abs < min {
                ActionValue::Axis(0.0)
            } else if abs > max {
                ActionValue::Axis(v.signum())
            } else {
                let remapped = v.signum() * (abs - min) / (max - min);
                ActionValue::Axis(remapped)
            }
        }
        ActionValue::Vector2([x, y]) => {
            let mag = (x * x + y * y).sqrt();
            if mag < min {
                ActionValue::Vector2([0.0, 0.0])
            } else if mag > max {
                ActionValue::Vector2([x / mag, y / mag])
            } else {
                let new_mag = (mag - min) / (max - min);
                ActionValue::Vector2([x / mag * new_mag, y / mag * new_mag])
            }
        }
        ActionValue::Vector3([x, y, z]) => {
            let mag = (x * x + y * y + z * z).sqrt();
            if mag < min {
                ActionValue::Vector3([0.0, 0.0, 0.0])
            } else if mag > max {
                ActionValue::Vector3([x / mag, y / mag, z / mag])
            } else {
                let new_mag = (mag - min) / (max - min);
                ActionValue::Vector3([x / mag * new_mag, y / mag * new_mag, z / mag * new_mag])
            }
        }
    }
}

fn apply_normalize(value: ActionValue) -> ActionValue {
    match value {
        ActionValue::None
        | ActionValue::Bool(_)
        | ActionValue::Quaternion(_)
        | ActionValue::Pose { .. }
        | ActionValue::Custom { .. } => value,
        ActionValue::Axis(v) => ActionValue::Axis(v.clamp(0.0, 1.0)),
        ActionValue::Vector2([x, y]) => {
            let mag = (x * x + y * y).sqrt();
            if mag == 0.0 {
                ActionValue::Vector2([0.0, 0.0])
            } else {
                ActionValue::Vector2([x / mag, y / mag])
            }
        }
        ActionValue::Vector3([x, y, z]) => {
            let mag = (x * x + y * y + z * z).sqrt();
            if mag == 0.0 {
                ActionValue::Vector3([0.0, 0.0, 0.0])
            } else {
                ActionValue::Vector3([x / mag, y / mag, z / mag])
            }
        }
    }
}

fn apply_invert(value: ActionValue) -> ActionValue {
    match value {
        ActionValue::Axis(v) => ActionValue::Axis(-v),
        _ => value,
    }
}

fn apply_invert_vector2(invert_x: bool, invert_y: bool, value: ActionValue) -> ActionValue {
    match value {
        ActionValue::Vector2([x, y]) => {
            let x = if invert_x { -x } else { x };
            let y = if invert_y { -y } else { y };
            ActionValue::Vector2([x, y])
        }
        _ => value,
    }
}

fn apply_scale_vector2(sx: f32, sy: f32, value: ActionValue) -> ActionValue {
    match value {
        ActionValue::Vector2([x, y]) => ActionValue::Vector2([x * sx, y * sy]),
        _ => value,
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ProcessorParseError {
    #[error("unknown processor: {0}")]
    UnknownProcessor(String),
    #[error("invalid parameter: {0}")]
    InvalidParameter(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadzone_axis_below_threshold_returns_zero() {
        let p = Processor::Deadzone(0.2);
        assert_eq!(p.apply(ActionValue::Axis(0.1)), ActionValue::Axis(0.0));
        assert_eq!(p.apply(ActionValue::Axis(-0.1)), ActionValue::Axis(0.0));
    }

    #[test]
    fn deadzone_axis_above_threshold_remaps() {
        let p = Processor::Deadzone(0.2);
        let result = p.apply(ActionValue::Axis(0.6));
        if let ActionValue::Axis(v) = result {
            let expected = (0.6_f32 - 0.2) / (1.0 - 0.2);
            assert!((v - expected).abs() < 1e-6, "got {v}, expected {expected}");
        } else {
            panic!("expected Axis variant");
        }
    }

    #[test]
    fn deadzone_axis_negative_above_threshold_remaps() {
        let p = Processor::Deadzone(0.2);
        let result = p.apply(ActionValue::Axis(-0.6));
        if let ActionValue::Axis(v) = result {
            let expected = -(0.6_f32 - 0.2) / (1.0 - 0.2);
            assert!((v - expected).abs() < 1e-6, "got {v}, expected {expected}");
        } else {
            panic!("expected Axis variant");
        }
    }

    #[test]
    fn deadzone_vector2_below_threshold_returns_zero() {
        let p = Processor::Deadzone(0.3);
        let result = p.apply(ActionValue::Vector2([0.1, 0.1]));
        if let ActionValue::Vector2([x, y]) = result {
            assert!((x).abs() < 1e-6);
            assert!((y).abs() < 1e-6);
        } else {
            panic!("expected Vector2 variant");
        }
    }

    #[test]
    fn deadzone_vector2_above_threshold_scales_radially() {
        let p = Processor::Deadzone(0.2);
        let result = p.apply(ActionValue::Vector2([0.6, 0.0]));
        if let ActionValue::Vector2([x, y]) = result {
            let mag = x * x + y * y;
            assert!(mag > 0.0);
            assert!((y).abs() < 1e-6);
        } else {
            panic!("expected Vector2 variant");
        }
    }

    #[test]
    fn deadzone_bool_passes_through() {
        let p = Processor::Deadzone(0.5);
        assert_eq!(p.apply(ActionValue::Bool(true)), ActionValue::Bool(true));
        assert_eq!(p.apply(ActionValue::Bool(false)), ActionValue::Bool(false));
    }

    #[test]
    fn scale_axis() {
        let p = Processor::Scale(2.0);
        assert_eq!(p.apply(ActionValue::Axis(0.5)), ActionValue::Axis(1.0));
    }

    #[test]
    fn scale_vector2() {
        let p = Processor::Scale(3.0);
        assert_eq!(
            p.apply(ActionValue::Vector2([1.0, 2.0])),
            ActionValue::Vector2([3.0, 6.0])
        );
    }

    #[test]
    fn scale_bool_passes_through() {
        let p = Processor::Scale(10.0);
        assert_eq!(p.apply(ActionValue::Bool(true)), ActionValue::Bool(true));
    }

    #[test]
    fn clamp_axis_within_range_unchanged() {
        let p = Processor::Clamp(1.0);
        assert_eq!(p.apply(ActionValue::Axis(0.5)), ActionValue::Axis(0.5));
    }

    #[test]
    fn clamp_axis_above_max_clamped() {
        let p = Processor::Clamp(1.0);
        assert_eq!(p.apply(ActionValue::Axis(2.0)), ActionValue::Axis(1.0));
        assert_eq!(p.apply(ActionValue::Axis(-2.0)), ActionValue::Axis(-1.0));
    }

    #[test]
    fn clamp_vector2_within_range_unchanged() {
        let p = Processor::Clamp(2.0);
        let result = p.apply(ActionValue::Vector2([1.0, 1.0]));
        assert_eq!(result, ActionValue::Vector2([1.0, 1.0]));
    }

    #[test]
    fn clamp_vector2_magnitude_exceeds_max() {
        let p = Processor::Clamp(1.0);
        let result = p.apply(ActionValue::Vector2([3.0, 4.0]));
        if let ActionValue::Vector2([x, y]) = result {
            let mag = (x * x + y * y).sqrt();
            assert!((mag - 1.0).abs() < 1e-6, "magnitude was {mag}");
        } else {
            panic!("expected Vector2 variant");
        }
    }

    #[test]
    fn threshold_axis_converts_to_bool() {
        let p = Processor::Threshold(0.5);
        assert_eq!(p.apply(ActionValue::Axis(0.6)), ActionValue::Bool(true));
        assert_eq!(p.apply(ActionValue::Axis(0.4)), ActionValue::Bool(false));
        assert_eq!(p.apply(ActionValue::Axis(0.5)), ActionValue::Bool(true));
        assert_eq!(p.apply(ActionValue::Axis(-0.6)), ActionValue::Bool(true));
    }

    #[test]
    fn threshold_vector2_converts_to_bool() {
        let p = Processor::Threshold(0.5);
        assert_eq!(
            p.apply(ActionValue::Vector2([0.4, 0.0])),
            ActionValue::Bool(false)
        );
        assert_eq!(
            p.apply(ActionValue::Vector2([0.6, 0.0])),
            ActionValue::Bool(true)
        );
    }

    #[test]
    fn threshold_bool_passes_through() {
        let p = Processor::Threshold(0.5);
        assert_eq!(p.apply(ActionValue::Bool(true)), ActionValue::Bool(true));
    }

    #[test]
    fn curve_below_first_point_returns_first_y() {
        let p = Processor::Curve(vec![[0.0, 0.0], [0.5, 0.25], [1.0, 1.0]]);
        assert_eq!(p.apply(ActionValue::Axis(-1.0)), ActionValue::Axis(0.0));
    }

    #[test]
    fn curve_above_last_point_returns_last_y() {
        let p = Processor::Curve(vec![[0.0, 0.0], [0.5, 0.25], [1.0, 1.0]]);
        assert_eq!(p.apply(ActionValue::Axis(2.0)), ActionValue::Axis(1.0));
    }

    #[test]
    fn curve_interpolates_between_points() {
        let p = Processor::Curve(vec![[0.0, 0.0], [1.0, 2.0]]);
        if let ActionValue::Axis(v) = p.apply(ActionValue::Axis(0.5)) {
            assert!((v - 1.0).abs() < 1e-6, "got {v}");
        } else {
            panic!("expected Axis variant");
        }
    }

    #[test]
    fn curve_bool_and_vector2_pass_through() {
        let p = Processor::Curve(vec![[0.0, 0.0], [1.0, 1.0]]);
        assert_eq!(p.apply(ActionValue::Bool(true)), ActionValue::Bool(true));
        assert_eq!(
            p.apply(ActionValue::Vector2([0.5, 0.5])),
            ActionValue::Vector2([0.5, 0.5])
        );
    }

    #[test]
    fn apply_chain_applies_in_order() {
        let processors = vec![Processor::Scale(2.0), Processor::Clamp(1.0)];
        let result = apply_chain(&processors, ActionValue::Axis(0.8));
        assert_eq!(result, ActionValue::Axis(1.0));
    }

    #[test]
    fn apply_chain_empty_is_identity() {
        let result = apply_chain(&[], ActionValue::Axis(0.7));
        assert_eq!(result, ActionValue::Axis(0.7));
    }

    #[test]
    fn parse_deadzone() {
        let p = Processor::parse("Deadzone(0.15)").unwrap();
        assert_eq!(p, Processor::Deadzone(0.15));
    }

    #[test]
    fn parse_scale() {
        let p = Processor::parse("Scale(2.0)").unwrap();
        assert_eq!(p, Processor::Scale(2.0));
    }

    #[test]
    fn parse_clamp() {
        let p = Processor::parse("Clamp(1.0)").unwrap();
        assert_eq!(p, Processor::Clamp(1.0));
    }

    #[test]
    fn parse_threshold() {
        let p = Processor::parse("Threshold(0.5)").unwrap();
        assert_eq!(p, Processor::Threshold(0.5));
    }

    #[test]
    fn parse_curve() {
        let p = Processor::parse("Curve(0.0:0.0, 0.5:0.25, 1.0:1.0)").unwrap();
        assert_eq!(
            p,
            Processor::Curve(vec![[0.0, 0.0], [0.5, 0.25], [1.0, 1.0]])
        );
    }

    #[test]
    fn parse_unknown_returns_error() {
        let result = Processor::parse("Frobnicator(1.0)");
        assert!(matches!(
            result,
            Err(ProcessorParseError::UnknownProcessor(_))
        ));
    }

    #[test]
    fn parse_invalid_parameter_returns_error() {
        let result = Processor::parse("Scale(not_a_number)");
        assert!(matches!(
            result,
            Err(ProcessorParseError::InvalidParameter(_))
        ));
    }

    // --- StickDeadzone tests ---

    #[test]
    fn stick_deadzone_vector2_below_min_returns_zero() {
        let p = Processor::StickDeadzone {
            min: 0.15,
            max: 0.95,
        };
        let result = p.apply(ActionValue::Vector2([0.1, 0.0]));
        assert_eq!(result, ActionValue::Vector2([0.0, 0.0]));
    }

    #[test]
    fn stick_deadzone_vector2_above_max_normalizes() {
        let p = Processor::StickDeadzone {
            min: 0.15,
            max: 0.95,
        };
        let result = p.apply(ActionValue::Vector2([1.0, 0.0]));
        if let ActionValue::Vector2([x, y]) = result {
            let mag = (x * x + y * y).sqrt();
            assert!((mag - 1.0).abs() < 1e-6, "expected unit length, got {mag}");
        } else {
            panic!("expected Vector2 variant");
        }
    }

    #[test]
    fn stick_deadzone_vector2_in_range_remaps() {
        let p = Processor::StickDeadzone { min: 0.2, max: 1.0 };
        let result = p.apply(ActionValue::Vector2([0.6, 0.0]));
        if let ActionValue::Vector2([x, y]) = result {
            let expected_mag = (0.6 - 0.2) / (1.0 - 0.2);
            assert!(
                (x - expected_mag).abs() < 1e-6,
                "got x={x}, expected {expected_mag}"
            );
            assert!(y.abs() < 1e-6);
        } else {
            panic!("expected Vector2 variant");
        }
    }

    #[test]
    fn stick_deadzone_axis_below_min_returns_zero() {
        let p = Processor::StickDeadzone {
            min: 0.15,
            max: 0.95,
        };
        assert_eq!(p.apply(ActionValue::Axis(0.1)), ActionValue::Axis(0.0));
    }

    #[test]
    fn stick_deadzone_axis_above_max_clamps_to_sign() {
        let p = Processor::StickDeadzone {
            min: 0.15,
            max: 0.95,
        };
        assert_eq!(p.apply(ActionValue::Axis(1.0)), ActionValue::Axis(1.0));
        assert_eq!(p.apply(ActionValue::Axis(-1.0)), ActionValue::Axis(-1.0));
    }

    #[test]
    fn stick_deadzone_axis_in_range_remaps() {
        let p = Processor::StickDeadzone { min: 0.2, max: 1.0 };
        let result = p.apply(ActionValue::Axis(0.6));
        if let ActionValue::Axis(v) = result {
            let expected = (0.6 - 0.2) / (1.0 - 0.2);
            assert!((v - expected).abs() < 1e-6, "got {v}, expected {expected}");
        } else {
            panic!("expected Axis variant");
        }
    }

    #[test]
    fn stick_deadzone_bool_passes_through() {
        let p = Processor::StickDeadzone {
            min: 0.15,
            max: 0.95,
        };
        assert_eq!(p.apply(ActionValue::Bool(true)), ActionValue::Bool(true));
        assert_eq!(p.apply(ActionValue::Bool(false)), ActionValue::Bool(false));
    }

    // --- Normalize tests ---

    #[test]
    fn normalize_vector2_normalizes_to_unit() {
        let p = Processor::Normalize;
        let result = p.apply(ActionValue::Vector2([3.0, 4.0]));
        if let ActionValue::Vector2([x, y]) = result {
            let mag = (x * x + y * y).sqrt();
            assert!((mag - 1.0).abs() < 1e-6, "expected unit length, got {mag}");
            assert!((x - 0.6).abs() < 1e-6, "expected x=0.6, got {x}");
            assert!((y - 0.8).abs() < 1e-6, "expected y=0.8, got {y}");
        } else {
            panic!("expected Vector2 variant");
        }
    }

    #[test]
    fn normalize_vector2_zero_passes_through() {
        let p = Processor::Normalize;
        assert_eq!(
            p.apply(ActionValue::Vector2([0.0, 0.0])),
            ActionValue::Vector2([0.0, 0.0])
        );
    }

    #[test]
    fn normalize_axis_clamps_to_zero_one() {
        let p = Processor::Normalize;
        assert_eq!(p.apply(ActionValue::Axis(0.5)), ActionValue::Axis(0.5));
        assert_eq!(p.apply(ActionValue::Axis(2.0)), ActionValue::Axis(1.0));
        assert_eq!(p.apply(ActionValue::Axis(-0.5)), ActionValue::Axis(0.0));
    }

    #[test]
    fn normalize_bool_passes_through() {
        let p = Processor::Normalize;
        assert_eq!(p.apply(ActionValue::Bool(true)), ActionValue::Bool(true));
        assert_eq!(p.apply(ActionValue::Bool(false)), ActionValue::Bool(false));
    }

    // --- Invert tests ---

    #[test]
    fn invert_axis_negates() {
        let p = Processor::Invert;
        assert_eq!(p.apply(ActionValue::Axis(0.5)), ActionValue::Axis(-0.5));
        assert_eq!(p.apply(ActionValue::Axis(-1.0)), ActionValue::Axis(1.0));
        assert_eq!(p.apply(ActionValue::Axis(0.0)), ActionValue::Axis(-0.0));
    }

    #[test]
    fn invert_bool_passes_through() {
        let p = Processor::Invert;
        assert_eq!(p.apply(ActionValue::Bool(true)), ActionValue::Bool(true));
    }

    #[test]
    fn invert_vector2_passes_through() {
        let p = Processor::Invert;
        assert_eq!(
            p.apply(ActionValue::Vector2([1.0, 2.0])),
            ActionValue::Vector2([1.0, 2.0])
        );
    }

    // --- InvertVector2 tests ---

    #[test]
    fn invert_vector2_both_axes() {
        let p = Processor::InvertVector2 {
            invert_x: true,
            invert_y: true,
        };
        assert_eq!(
            p.apply(ActionValue::Vector2([1.0, 2.0])),
            ActionValue::Vector2([-1.0, -2.0])
        );
    }

    #[test]
    fn invert_vector2_x_only() {
        let p = Processor::InvertVector2 {
            invert_x: true,
            invert_y: false,
        };
        assert_eq!(
            p.apply(ActionValue::Vector2([1.0, 2.0])),
            ActionValue::Vector2([-1.0, 2.0])
        );
    }

    #[test]
    fn invert_vector2_y_only() {
        let p = Processor::InvertVector2 {
            invert_x: false,
            invert_y: true,
        };
        assert_eq!(
            p.apply(ActionValue::Vector2([1.0, 2.0])),
            ActionValue::Vector2([1.0, -2.0])
        );
    }

    #[test]
    fn invert_vector2_neither_axis() {
        let p = Processor::InvertVector2 {
            invert_x: false,
            invert_y: false,
        };
        assert_eq!(
            p.apply(ActionValue::Vector2([1.0, 2.0])),
            ActionValue::Vector2([1.0, 2.0])
        );
    }

    #[test]
    fn invert_vector2_bool_passes_through() {
        let p = Processor::InvertVector2 {
            invert_x: true,
            invert_y: true,
        };
        assert_eq!(p.apply(ActionValue::Bool(true)), ActionValue::Bool(true));
    }

    #[test]
    fn invert_vector2_axis_passes_through() {
        let p = Processor::InvertVector2 {
            invert_x: true,
            invert_y: true,
        };
        assert_eq!(p.apply(ActionValue::Axis(0.5)), ActionValue::Axis(0.5));
    }

    // --- ScaleVector2 tests ---

    #[test]
    fn scale_vector2_per_axis() {
        let p = Processor::ScaleVector2 { x: 2.0, y: 3.0 };
        assert_eq!(
            p.apply(ActionValue::Vector2([1.0, 2.0])),
            ActionValue::Vector2([2.0, 6.0])
        );
    }

    #[test]
    fn scale_vector2_zero_factors() {
        let p = Processor::ScaleVector2 { x: 0.0, y: 0.0 };
        assert_eq!(
            p.apply(ActionValue::Vector2([5.0, 10.0])),
            ActionValue::Vector2([0.0, 0.0])
        );
    }

    #[test]
    fn scale_vector2_bool_passes_through() {
        let p = Processor::ScaleVector2 { x: 2.0, y: 3.0 };
        assert_eq!(p.apply(ActionValue::Bool(true)), ActionValue::Bool(true));
    }

    #[test]
    fn scale_vector2_axis_passes_through() {
        let p = Processor::ScaleVector2 { x: 2.0, y: 3.0 };
        assert_eq!(p.apply(ActionValue::Axis(0.5)), ActionValue::Axis(0.5));
    }

    // --- Parse tests for new variants ---

    #[test]
    fn parse_stick_deadzone() {
        let p = Processor::parse("StickDeadzone(0.15, 0.95)").unwrap();
        assert_eq!(
            p,
            Processor::StickDeadzone {
                min: 0.15,
                max: 0.95
            }
        );
    }

    #[test]
    fn parse_normalize() {
        let p = Processor::parse("Normalize").unwrap();
        assert_eq!(p, Processor::Normalize);
    }

    #[test]
    fn parse_invert() {
        let p = Processor::parse("Invert").unwrap();
        assert_eq!(p, Processor::Invert);
    }

    #[test]
    fn parse_invert_vector2() {
        let p = Processor::parse("InvertVector2(true, false)").unwrap();
        assert_eq!(
            p,
            Processor::InvertVector2 {
                invert_x: true,
                invert_y: false
            }
        );
    }

    #[test]
    fn parse_scale_vector2() {
        let p = Processor::parse("ScaleVector2(2.0, 1.5)").unwrap();
        assert_eq!(p, Processor::ScaleVector2 { x: 2.0, y: 1.5 });
    }

    #[test]
    fn parse_normalize_no_parens_needed() {
        let result = Processor::parse("Normalize");
        assert!(result.is_ok());
    }

    #[test]
    fn parse_invert_no_parens_needed() {
        let result = Processor::parse("Invert");
        assert!(result.is_ok());
    }

    #[test]
    fn parse_stick_deadzone_invalid_params() {
        let result = Processor::parse("StickDeadzone(0.15)");
        assert!(matches!(
            result,
            Err(ProcessorParseError::InvalidParameter(_))
        ));
    }

    #[test]
    fn parse_invert_vector2_invalid_params() {
        let result = Processor::parse("InvertVector2(yes, no)");
        assert!(matches!(
            result,
            Err(ProcessorParseError::InvalidParameter(_))
        ));
    }
}
