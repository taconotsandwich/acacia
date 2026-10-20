use std::path::Path;

use acacia_app::SettingsScope;
use glam::{EulerRot, Quat};

use super::EditorStateError;

/// Read and parse `settings/<scope>/<key>.acaciadata` from `project_dir`, or
/// `None` if no project is open, the scope keeps no settings in the project,
/// the file is absent, or it fails to parse. The inspector falls back to
/// empty values in that case.
pub(super) fn read_settings_table(
    project_dir: &Path,
    scope: SettingsScope,
    key: &str,
) -> Option<acacia_binary::Table> {
    if project_dir.as_os_str().is_empty() {
        return None;
    }
    read_settings_file(&scope.file(project_dir, None, key)?)
}

/// Read and parse the settings file at `path`, or `None` if it is absent or
/// fails to parse.
pub(super) fn read_settings_file(path: &Path) -> Option<acacia_binary::Table> {
    let text = std::fs::read_to_string(path).ok()?;
    toml::from_str::<acacia_binary::Table>(&text).ok()
}

/// Split the comma-separated value of `key` (a fixed-size CSV array field) into
/// exactly `len` slot strings, padding absent slots with the empty string. A
/// missing key or non-string value yields all-empty slots.
pub(super) fn settings_csv_slots(
    table: Option<&acacia_binary::Table>,
    key: &str,
    len: usize,
) -> Vec<String> {
    let csv = table
        .and_then(|table| table.get(key))
        .and_then(acacia_binary::Value::as_str)
        .unwrap_or_default();
    let mut slots: Vec<String> = if csv.is_empty() {
        Vec::new()
    } else {
        csv.split(',').map(|part| part.trim().to_string()).collect()
    };
    slots.resize_with(len, String::new);
    slots.truncate(len);
    slots
}

/// Format a settings TOML value for display in an inspector row. Scalars render
/// as their bare value; arrays render as comma-separated components (matching the
/// vec2/vec3 widget input format).
pub(super) fn format_settings_value(value: &acacia_binary::Value) -> String {
    match value {
        acacia_binary::Value::String(text) => text.clone(),
        acacia_binary::Value::Integer(number) => number.to_string(),
        acacia_binary::Value::Float(number) => format_f32_lossless(*number as f32),
        acacia_binary::Value::Boolean(flag) => flag.to_string(),
        acacia_binary::Value::Array(items) => items
            .iter()
            .map(format_settings_value)
            .collect::<Vec<_>>()
            .join(", "),
        other => other.to_string(),
    }
}

pub(super) fn format_vec3(value: [f32; 3]) -> String {
    format!("{:.3}, {:.3}, {:.3}", value[0], value[1], value[2])
}

pub(super) fn format_vec2(value: [f32; 2]) -> String {
    format!("{:.3}, {:.3}", value[0], value[1])
}

pub(super) fn format_f32(value: f32) -> String {
    format!("{value:.3}")
}

/// Format a 3D node's rotation quaternion as Euler degrees for the inspector's
/// Transform section, matching the `{:.3}` precision `format_vec3`/`format_f32`
/// use elsewhere in Transform rows. Storage stays quaternion-based (see
/// [`parse_euler_degrees_to_quat`]); this is a display-only conversion.
pub(super) fn format_euler_degrees(value: [f32; 4]) -> String {
    let (x, y, z) = Quat::from_xyzw(value[0], value[1], value[2], value[3]).to_euler(EulerRot::XYZ);
    // `to_euler` on an identity-like quaternion can yield -0.0 components;
    // normalize those to +0.0 so the row never displays a stray "-0.000"
    // (the same class of noisy-float-display bug this conversion exists to fix).
    let degrees = [x.to_degrees(), y.to_degrees(), z.to_degrees()].map(|component| {
        if component == 0.0 {
            0.0
        } else {
            component
        }
    });
    format_vec3(degrees)
}

pub(super) fn format_vec3_lossless(value: [f32; 3]) -> String {
    format!(
        "{}, {}, {}",
        format_f32_lossless(value[0]),
        format_f32_lossless(value[1]),
        format_f32_lossless(value[2])
    )
}

pub(super) fn format_vec2_lossless(value: [f32; 2]) -> String {
    format!(
        "{}, {}",
        format_f32_lossless(value[0]),
        format_f32_lossless(value[1])
    )
}

pub(super) fn format_quat_lossless(value: [f32; 4]) -> String {
    format!(
        "{}, {}, {}, {}",
        format_f32_lossless(value[0]),
        format_f32_lossless(value[1]),
        format_f32_lossless(value[2]),
        format_f32_lossless(value[3])
    )
}

pub(super) fn format_f32_lossless(value: f32) -> String {
    value.to_string()
}

pub(super) fn parse_vec3(value: &str) -> Result<[f32; 3], EditorStateError> {
    let values = parse_f32_list(value, 3)?;
    Ok([values[0], values[1], values[2]])
}

pub(super) fn parse_vec2(value: &str) -> Result<[f32; 2], EditorStateError> {
    let values = parse_f32_list(value, 2)?;
    Ok([values[0], values[1]])
}

pub(super) fn parse_f32_scalar(value: &str) -> Result<f32, EditorStateError> {
    let values = parse_f32_list(value, 1)?;
    Ok(values[0])
}

/// Parse a "x, y, z" Euler-degrees triple (as typed into the Transform
/// Rotation row) into the quaternion `[x, y, z, w]` the node stores. Inverse of
/// [`format_euler_degrees`]; uses the same `EulerRot::XYZ` convention.
pub(super) fn parse_euler_degrees_to_quat(value: &str) -> Result<[f32; 4], EditorStateError> {
    let values = parse_f32_list(value, 3)?;
    let quat = Quat::from_euler(
        EulerRot::XYZ,
        values[0].to_radians(),
        values[1].to_radians(),
        values[2].to_radians(),
    );
    Ok([quat.x, quat.y, quat.z, quat.w])
}

fn parse_f32_list(value: &str, expected_len: usize) -> Result<Vec<f32>, EditorStateError> {
    let parts = value
        .split([',', ' '])
        .filter(|part| !part.trim().is_empty())
        .collect::<Vec<_>>();
    if parts.len() != expected_len {
        return Err(EditorStateError::InvalidTransformInput {
            value: value.to_string(),
            message: format!("expected {expected_len} numeric values"),
        });
    }

    parts
        .into_iter()
        .map(|part| {
            part.parse::<f32>()
                .map_err(|err| EditorStateError::InvalidTransformInput {
                    value: value.to_string(),
                    message: err.to_string(),
                })
        })
        .collect()
}
