use serde::{Deserialize, Serialize};

use crate::types::InputValue;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Processor {
    Deadzone(f32),
    Scale(f32),
    ScaleByDeltaTime,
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
    pub fn apply(&self, value: InputValue, frame_delta: f64) -> InputValue {
        match self {
            Processor::Deadzone(min) => apply_deadzone(*min, value),
            Processor::Scale(factor) => apply_scale(*factor, value),
            Processor::ScaleByDeltaTime => apply_scale(frame_delta as f32, value),
            Processor::Clamp(max) => apply_clamp(*max, value),
            Processor::Threshold(threshold) => apply_threshold(*threshold, value),
            Processor::Curve(points) => apply_curve(points, value),
            Processor::StickDeadzone { min, max } => apply_stick_deadzone(*min, *max, value),
            Processor::Normalize => apply_normalize(value),
            Processor::Invert => apply_invert(value),
            Processor::InvertVector2 { invert_x, invert_y } => apply_invert_vector2(*invert_x, *invert_y, value),
            Processor::ScaleVector2 { x, y } => apply_scale_vector2(*x, *y, value),
        }
    }

    pub fn parse(s: &str) -> Result<Processor, ProcessorParseError> {
        let s = s.trim();

        match s {
            "ScaleByDeltaTime" => return Ok(Processor::ScaleByDeltaTime),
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

pub fn apply_chain(processors: &[Processor], value: InputValue, frame_delta: f64) -> InputValue {
    processors.iter().fold(value, |v, p| p.apply(v, frame_delta))
}

fn apply_deadzone(min: f32, value: InputValue) -> InputValue {
    match value {
        InputValue::None
        | InputValue::Bool(_)
        | InputValue::Quaternion(_)
        | InputValue::Pose { .. }
        | InputValue::Custom { .. } => value,
        InputValue::Axis(v) => {
            let abs = v.abs();
            if abs < min {
                InputValue::Axis(0.0)
            } else {
                let remapped = v.signum() * (abs - min) / (1.0 - min);
                InputValue::Axis(remapped)
            }
        }
        InputValue::Vector2([x, y]) => {
            let mag = (x * x + y * y).sqrt();
            if mag < min {
                InputValue::Vector2([0.0, 0.0])
            } else {
                let scale = (mag - min) / ((1.0 - min) * mag);
                InputValue::Vector2([x * scale, y * scale])
            }
        }
        InputValue::Vector3([x, y, z]) => {
            let mag = (x * x + y * y + z * z).sqrt();
            if mag < min {
                InputValue::Vector3([0.0, 0.0, 0.0])
            } else {
                let scale = (mag - min) / ((1.0 - min) * mag);
                InputValue::Vector3([x * scale, y * scale, z * scale])
            }
        }
    }
}

fn apply_scale(factor: f32, value: InputValue) -> InputValue {
    match value {
        InputValue::None
        | InputValue::Bool(_)
        | InputValue::Quaternion(_)
        | InputValue::Pose { .. }
        | InputValue::Custom { .. } => value,
        InputValue::Axis(v) => InputValue::Axis(v * factor),
        InputValue::Vector2([x, y]) => InputValue::Vector2([x * factor, y * factor]),
        InputValue::Vector3([x, y, z]) => InputValue::Vector3([x * factor, y * factor, z * factor]),
    }
}

fn apply_clamp(max: f32, value: InputValue) -> InputValue {
    match value {
        InputValue::None
        | InputValue::Bool(_)
        | InputValue::Quaternion(_)
        | InputValue::Pose { .. }
        | InputValue::Custom { .. } => value,
        InputValue::Axis(v) => InputValue::Axis(v.clamp(-max, max)),
        InputValue::Vector2([x, y]) => {
            let mag = (x * x + y * y).sqrt();
            if mag > max {
                let scale = max / mag;
                InputValue::Vector2([x * scale, y * scale])
            } else {
                value
            }
        }
        InputValue::Vector3([x, y, z]) => {
            let mag = (x * x + y * y + z * z).sqrt();
            if mag > max {
                let scale = max / mag;
                InputValue::Vector3([x * scale, y * scale, z * scale])
            } else {
                value
            }
        }
    }
}

fn apply_threshold(threshold: f32, value: InputValue) -> InputValue {
    match value {
        InputValue::None
        | InputValue::Bool(_)
        | InputValue::Quaternion(_)
        | InputValue::Pose { .. }
        | InputValue::Custom { .. } => value,
        InputValue::Axis(v) => InputValue::Bool(v.abs() >= threshold),
        InputValue::Vector2([x, y]) => {
            let mag = (x * x + y * y).sqrt();
            InputValue::Bool(mag >= threshold)
        }
        InputValue::Vector3([x, y, z]) => {
            let mag = (x * x + y * y + z * z).sqrt();
            InputValue::Bool(mag >= threshold)
        }
    }
}

fn apply_curve(points: &[[f32; 2]], value: InputValue) -> InputValue {
    match value {
        InputValue::None
        | InputValue::Bool(_)
        | InputValue::Vector2(_)
        | InputValue::Vector3(_)
        | InputValue::Quaternion(_)
        | InputValue::Pose { .. }
        | InputValue::Custom { .. } => value,
        InputValue::Axis(v) => {
            if points.is_empty() {
                return value;
            }
            if v <= points[0][0] {
                return InputValue::Axis(points[0][1]);
            }
            let last = points[points.len() - 1];
            if v >= last[0] {
                return InputValue::Axis(last[1]);
            }
            for window in points.windows(2) {
                let [x0, y0] = window[0];
                let [x1, y1] = window[1];
                if v >= x0 && v <= x1 {
                    let t = (v - x0) / (x1 - x0);
                    return InputValue::Axis(y0 + t * (y1 - y0));
                }
            }
            value
        }
    }
}

fn apply_stick_deadzone(min: f32, max: f32, value: InputValue) -> InputValue {
    match value {
        InputValue::None
        | InputValue::Bool(_)
        | InputValue::Quaternion(_)
        | InputValue::Pose { .. }
        | InputValue::Custom { .. } => value,
        InputValue::Axis(v) => {
            let abs = v.abs();
            if abs < min {
                InputValue::Axis(0.0)
            } else if abs > max {
                InputValue::Axis(v.signum())
            } else {
                let remapped = v.signum() * (abs - min) / (max - min);
                InputValue::Axis(remapped)
            }
        }
        InputValue::Vector2([x, y]) => {
            let mag = (x * x + y * y).sqrt();
            if mag < min {
                InputValue::Vector2([0.0, 0.0])
            } else if mag > max {
                InputValue::Vector2([x / mag, y / mag])
            } else {
                let new_mag = (mag - min) / (max - min);
                InputValue::Vector2([x / mag * new_mag, y / mag * new_mag])
            }
        }
        InputValue::Vector3([x, y, z]) => {
            let mag = (x * x + y * y + z * z).sqrt();
            if mag < min {
                InputValue::Vector3([0.0, 0.0, 0.0])
            } else if mag > max {
                InputValue::Vector3([x / mag, y / mag, z / mag])
            } else {
                let new_mag = (mag - min) / (max - min);
                InputValue::Vector3([x / mag * new_mag, y / mag * new_mag, z / mag * new_mag])
            }
        }
    }
}

fn apply_normalize(value: InputValue) -> InputValue {
    match value {
        InputValue::None
        | InputValue::Bool(_)
        | InputValue::Quaternion(_)
        | InputValue::Pose { .. }
        | InputValue::Custom { .. } => value,
        InputValue::Axis(v) => InputValue::Axis(v.clamp(0.0, 1.0)),
        InputValue::Vector2([x, y]) => {
            let mag = (x * x + y * y).sqrt();
            if mag == 0.0 {
                InputValue::Vector2([0.0, 0.0])
            } else {
                InputValue::Vector2([x / mag, y / mag])
            }
        }
        InputValue::Vector3([x, y, z]) => {
            let mag = (x * x + y * y + z * z).sqrt();
            if mag == 0.0 {
                InputValue::Vector3([0.0, 0.0, 0.0])
            } else {
                InputValue::Vector3([x / mag, y / mag, z / mag])
            }
        }
    }
}

fn apply_invert(value: InputValue) -> InputValue {
    match value {
        InputValue::Axis(v) => InputValue::Axis(-v),
        _ => value,
    }
}

fn apply_invert_vector2(invert_x: bool, invert_y: bool, value: InputValue) -> InputValue {
    match value {
        InputValue::Vector2([x, y]) => {
            let x = if invert_x { -x } else { x };
            let y = if invert_y { -y } else { y };
            InputValue::Vector2([x, y])
        }
        _ => value,
    }
}

fn apply_scale_vector2(sx: f32, sy: f32, value: InputValue) -> InputValue {
    match value {
        InputValue::Vector2([x, y]) => InputValue::Vector2([x * sx, y * sy]),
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
#[path = "tests/processor/mod.rs"]
mod tests;
