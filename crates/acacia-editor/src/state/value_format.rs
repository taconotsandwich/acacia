use std::path::Path;

use super::EditorStateError;

/// Read and parse `ProjectSettings/<key>.acaciadata` from `project_dir`, or
/// `None` if no project is open, the file is absent, or it fails to parse. The
/// inspector falls back to empty values in that case.
pub(super) fn read_settings_table(project_dir: &Path, key: &str) -> Option<toml::Table> {
    if project_dir.as_os_str().is_empty() {
        return None;
    }
    let path = project_dir
        .join("ProjectSettings")
        .join(format!("{key}.acaciadata"));
    let text = std::fs::read_to_string(path).ok()?;
    text.parse::<toml::Table>().ok()
}

/// Split the comma-separated value of `key` (a fixed-size CSV array field) into
/// exactly `len` slot strings, padding absent slots with the empty string. A
/// missing key or non-string value yields all-empty slots.
pub(super) fn settings_csv_slots(
    table: Option<&toml::Table>,
    key: &str,
    len: usize,
) -> Vec<String> {
    let csv = table
        .and_then(|table| table.get(key))
        .and_then(toml::Value::as_str)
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
pub(super) fn format_settings_value(value: &toml::Value) -> String {
    match value {
        toml::Value::String(text) => text.clone(),
        toml::Value::Integer(number) => number.to_string(),
        toml::Value::Float(number) => format_f32_lossless(*number as f32),
        toml::Value::Boolean(flag) => flag.to_string(),
        toml::Value::Array(items) => items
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

pub(super) fn format_quat(value: [f32; 4]) -> String {
    format!(
        "{:.3}, {:.3}, {:.3}, {:.3}",
        value[0], value[1], value[2], value[3]
    )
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

pub(super) fn parse_quat(value: &str) -> Result<[f32; 4], EditorStateError> {
    let values = parse_f32_list(value, 4)?;
    Ok([values[0], values[1], values[2], values[3]])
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
