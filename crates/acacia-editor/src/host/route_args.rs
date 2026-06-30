use std::{collections::BTreeMap, path::PathBuf};

use super::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue};

pub(crate) fn string_arg(
    request: &EditorHostRequest,
    name: &str,
) -> Result<String, EditorHostResponse> {
    request
        .arguments
        .get(name)
        .and_then(EditorHostValue::as_str)
        .map(str::to_string)
        .ok_or_else(|| {
            EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!("Route '{}' requires string argument '{name}'.", request.api),
            )
        })
}

pub(crate) fn no_world_document_response() -> EditorHostResponse {
    EditorHostResponse::error(EditorHostErrorKind::State, "No world document is loaded.")
}

pub(crate) fn optional_string_arg(request: &EditorHostRequest, name: &str) -> Option<String> {
    request
        .arguments
        .get(name)
        .and_then(EditorHostValue::as_str)
        .map(str::to_string)
}

pub(crate) fn asset_refresh_options_arg(
    request: &EditorHostRequest,
) -> Result<crate::project::ProjectAssetRefreshOptions, EditorHostResponse> {
    let Some(options) = request.arguments.get("options").and_then(object_field) else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!(
                "Route '{}' requires object argument 'options'.",
                request.api
            ),
        ));
    };
    let Some(mode) = object_string_field(options, "mode") else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Route '{}' requires options.mode.", request.api),
        ));
    };
    let mode = match mode.as_str() {
        "ScanOnly" => crate::project::ProjectAssetRefreshMode::ScanOnly,
        "ImportStale" => crate::project::ProjectAssetRefreshMode::ImportStale,
        _ => {
            return Err(EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Route '{}' received unknown asset refresh mode '{mode}'.",
                    request.api
                ),
            ))
        }
    };
    Ok(crate::project::ProjectAssetRefreshOptions { mode })
}

/// Parse an optional RGBA color argument (a list of exactly 4 numbers).
/// Coerce a host value to an `f64` (`F64`/`I64`/`U64`), or `None`.
pub(crate) fn host_number(value: &EditorHostValue) -> Option<f64> {
    match value {
        EditorHostValue::F64(value) => Some(*value),
        EditorHostValue::I64(value) => Some(*value as f64),
        EditorHostValue::U64(value) => Some(*value as f64),
        _ => None,
    }
}

/// Read a numeric argument (`F64`/`I64`/`U64`) as an `f64`, or `None` if absent
/// or not a number.
pub(crate) fn request_number(request: &EditorHostRequest, name: &str) -> Option<f64> {
    request.arguments.get(name).and_then(host_number)
}

/// Coerce a host value to a 3-component vector (a list of exactly 3 numbers).
#[cfg(feature = "editor-package-acacia-render3d")]
pub(crate) fn host_vec3(value: &EditorHostValue) -> Option<[f32; 3]> {
    match value {
        EditorHostValue::List(items) if items.len() == 3 => {
            let mut out = [0.0f32; 3];
            for (index, item) in items.iter().enumerate() {
                out[index] = host_number(item)? as f32;
            }
            Some(out)
        }
        _ => None,
    }
}

/// Coerce a host value to a 4-component vector (a list of exactly 4 numbers).
#[cfg(feature = "editor-package-acacia-render")]
pub(crate) fn host_vec4(value: &EditorHostValue) -> Option<[f32; 4]> {
    match value {
        EditorHostValue::List(items) if items.len() == 4 => {
            let mut out = [0.0f32; 4];
            for (index, item) in items.iter().enumerate() {
                out[index] = host_number(item)? as f32;
            }
            Some(out)
        }
        _ => None,
    }
}

/// Encode a 3-component vector as a host list value.
#[cfg(feature = "editor-package-acacia-render3d")]
pub(crate) fn vec3_value(value: [f32; 3]) -> EditorHostValue {
    EditorHostValue::List(vec![
        EditorHostValue::F64(value[0] as f64),
        EditorHostValue::F64(value[1] as f64),
        EditorHostValue::F64(value[2] as f64),
    ])
}

/// Parse the optional `directionalLights` argument for a lighting bake.
#[cfg(feature = "editor-package-acacia-render3d")]
pub(crate) fn parse_bake_directional_lights(
    request: &EditorHostRequest,
) -> Result<Vec<acacia_light::BakeDirectionalLight>, EditorHostResponse> {
    let mut lights = Vec::new();
    if let Some(EditorHostValue::List(items)) = request.arguments.get("directionalLights") {
        for item in items {
            let EditorHostValue::Object(fields) = item else {
                return Err(EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    "'directionalLights' entries must be objects { color, intensity }.",
                ));
            };
            let color = fields.get("color").and_then(host_vec3).unwrap_or([1.0; 3]);
            let intensity = fields.get("intensity").and_then(host_number).unwrap_or(1.0) as f32;
            lights.push(acacia_light::BakeDirectionalLight { color, intensity });
        }
    }
    Ok(lights)
}

/// Parse the optional `pointLights` argument for a lighting bake.
#[cfg(feature = "editor-package-acacia-render3d")]
pub(crate) fn parse_bake_point_lights(
    request: &EditorHostRequest,
) -> Result<Vec<acacia_light::BakePointLight>, EditorHostResponse> {
    let mut lights = Vec::new();
    if let Some(EditorHostValue::List(items)) = request.arguments.get("pointLights") {
        for item in items {
            let EditorHostValue::Object(fields) = item else {
                return Err(EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    "'pointLights' entries must be objects { position, color, intensity, range }.",
                ));
            };
            let position = fields.get("position").and_then(host_vec3).ok_or_else(|| {
                EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    "each point light needs a 'position' [x, y, z].",
                )
            })?;
            let color = fields.get("color").and_then(host_vec3).unwrap_or([1.0; 3]);
            let intensity = fields.get("intensity").and_then(host_number).unwrap_or(1.0) as f32;
            let range = fields.get("range").and_then(host_number).unwrap_or(0.0) as f32;
            lights.push(acacia_light::BakePointLight {
                position,
                color,
                intensity,
                range,
            });
        }
    }
    Ok(lights)
}

#[cfg(feature = "editor-package-acacia-render")]
pub(crate) fn optional_color_arg(
    request: &EditorHostRequest,
    name: &str,
) -> Result<Option<[f32; 4]>, EditorHostResponse> {
    let Some(value) = request.arguments.get(name) else {
        return Ok(None);
    };
    let EditorHostValue::List(items) = value else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Argument '{name}' must be a list of 4 numbers (RGBA)."),
        ));
    };
    if items.len() != 4 {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Argument '{name}' must contain exactly 4 numbers (RGBA)."),
        ));
    }
    let mut color = [0.0f32; 4];
    for (index, item) in items.iter().enumerate() {
        let component = match item {
            EditorHostValue::F64(value) => *value,
            EditorHostValue::I64(value) => *value as f64,
            EditorHostValue::U64(value) => *value as f64,
            _ => {
                return Err(EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    format!("Argument '{name}' contains a non-number component."),
                ))
            }
        };
        color[index] = component as f32;
    }
    Ok(Some(color))
}

pub(crate) fn list_string_arg(
    request: &EditorHostRequest,
    name: &str,
) -> Result<Vec<String>, EditorHostResponse> {
    let Some(EditorHostValue::List(values)) = request.arguments.get(name) else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!(
                "Route '{}' requires string list argument '{name}'.",
                request.api
            ),
        ));
    };
    values
        .iter()
        .map(|value| {
            value.as_str().map(str::to_string).ok_or_else(|| {
                EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    format!(
                        "Route '{}' requires every '{name}' item to be a string.",
                        request.api
                    ),
                )
            })
        })
        .collect()
}

pub(crate) fn write_engine_packages(
    project_root: &std::path::Path,
    requested: &[String],
) -> Result<(), String> {
    let manifest_path = project_root.join("acacia.toml");
    let text = std::fs::read_to_string(&manifest_path)
        .map_err(|err| format!("failed to read {}: {err}", manifest_path.display()))?;
    let mut document = text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|err| format!("failed to parse {}: {err}", manifest_path.display()))?;
    let mut enabled = toml_edit::Array::default();
    for package in requested {
        enabled.push(package.as_str());
    }
    enabled.set_trailing_comma(false);
    document["engine"]["packages"]["enabled"] = toml_edit::value(enabled);
    std::fs::write(&manifest_path, document.to_string())
        .map_err(|err| format!("failed to write {}: {err}", manifest_path.display()))?;
    Ok(())
}

pub(crate) fn project_path_from_options(
    request: &EditorHostRequest,
) -> Result<String, EditorHostResponse> {
    let Some(options) = request.arguments.get("options").and_then(object_field) else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!(
                "Route '{}' requires string argument 'path' or object argument 'options'.",
                request.api
            ),
        ));
    };
    let Some(name) = object_string_field(options, "name") else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Route '{}' requires options.name.", request.api),
        ));
    };
    let Some(location) = object_string_field(options, "location") else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Route '{}' requires options.location.", request.api),
        ));
    };
    Ok(PathBuf::from(location).join(name).display().to_string())
}

pub(crate) fn u64_arg(request: &EditorHostRequest, name: &str) -> Result<u64, EditorHostResponse> {
    request
        .arguments
        .get(name)
        .and_then(EditorHostValue::as_u64)
        .ok_or_else(|| {
            EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Route '{}' requires integer argument '{name}'.",
                    request.api
                ),
            )
        })
}

pub(crate) fn bool_arg(
    request: &EditorHostRequest,
    name: &str,
) -> Result<bool, EditorHostResponse> {
    request
        .arguments
        .get(name)
        .and_then(EditorHostValue::as_bool)
        .ok_or_else(|| {
            EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Route '{}' requires boolean argument '{name}'.",
                    request.api
                ),
            )
        })
}

pub(crate) fn i32_arg(request: &EditorHostRequest, name: &str) -> Result<i32, EditorHostResponse> {
    request
        .arguments
        .get(name)
        .and_then(EditorHostValue::as_i64)
        .and_then(|value| i32::try_from(value).ok())
        .ok_or_else(|| {
            EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Route '{}' requires 32-bit integer argument '{name}'.",
                    request.api
                ),
            )
        })
}

pub(crate) fn object_string_field(
    fields: &BTreeMap<String, EditorHostValue>,
    name: &str,
) -> Option<String> {
    fields
        .get(name)
        .and_then(EditorHostValue::as_str)
        .map(str::to_string)
}

pub(crate) fn object_list_string_field(
    fields: &BTreeMap<String, EditorHostValue>,
    name: &str,
) -> Option<Vec<String>> {
    let EditorHostValue::List(values) = fields.get(name)? else {
        return None;
    };
    values
        .iter()
        .map(|value| value.as_str().map(str::to_string))
        .collect()
}

pub(crate) fn object_bool_field(
    fields: &BTreeMap<String, EditorHostValue>,
    name: &str,
) -> Option<bool> {
    fields.get(name).and_then(EditorHostValue::as_bool)
}

pub(crate) fn object_i64_field(
    fields: &BTreeMap<String, EditorHostValue>,
    name: &str,
) -> Option<i64> {
    fields.get(name).and_then(EditorHostValue::as_i64)
}

pub(crate) fn object_f64_field(
    fields: &BTreeMap<String, EditorHostValue>,
    name: &str,
) -> Option<f64> {
    fields.get(name).and_then(EditorHostValue::as_f64)
}

pub(crate) fn object_field(value: &EditorHostValue) -> Option<&BTreeMap<String, EditorHostValue>> {
    match value {
        EditorHostValue::Object(fields) => Some(fields),
        _ => None,
    }
}

pub(crate) fn vec2_arg(
    request: &EditorHostRequest,
    object: Option<&BTreeMap<String, EditorHostValue>>,
    name: &str,
) -> Result<[f32; 2], EditorHostResponse> {
    fixed_f32_arg(request, object, name).and_then(|values| {
        values.try_into().map_err(|values: Vec<f32>| {
            EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Route '{}' requires argument '{name}' to have 2 numbers, got {}.",
                    request.api,
                    values.len()
                ),
            )
        })
    })
}

pub(crate) fn vec3_arg(
    request: &EditorHostRequest,
    object: Option<&BTreeMap<String, EditorHostValue>>,
    name: &str,
) -> Result<[f32; 3], EditorHostResponse> {
    fixed_f32_arg(request, object, name).and_then(|values| {
        values.try_into().map_err(|values: Vec<f32>| {
            EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Route '{}' requires argument '{name}' to have 3 numbers, got {}.",
                    request.api,
                    values.len()
                ),
            )
        })
    })
}

pub(crate) fn quat_arg(
    request: &EditorHostRequest,
    object: Option<&BTreeMap<String, EditorHostValue>>,
    name: &str,
) -> Result<[f32; 4], EditorHostResponse> {
    fixed_f32_arg(request, object, name).and_then(|values| {
        values.try_into().map_err(|values: Vec<f32>| {
            EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Route '{}' requires argument '{name}' to have 4 numbers, got {}.",
                    request.api,
                    values.len()
                ),
            )
        })
    })
}

pub(crate) fn f32_arg(
    request: &EditorHostRequest,
    object: Option<&BTreeMap<String, EditorHostValue>>,
    name: &str,
) -> Result<f32, EditorHostResponse> {
    let value = match object {
        Some(fields) => fields.get(name),
        None => request.arguments.get(name),
    }
    .ok_or_else(|| {
        EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Route '{}' requires argument '{name}'.", request.api),
        )
    })?;
    match value {
        EditorHostValue::String(value) => value.parse::<f32>().map_err(|err| {
            EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Route '{}' has invalid numeric value in argument '{name}': {err}.",
                    request.api
                ),
            )
        }),
        _ => value.as_f64().map(|value| value as f32).ok_or_else(|| {
            EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Route '{}' requires argument '{name}' to be a number.",
                    request.api
                ),
            )
        }),
    }
}

pub(crate) fn fixed_f32_arg(
    request: &EditorHostRequest,
    object: Option<&BTreeMap<String, EditorHostValue>>,
    name: &str,
) -> Result<Vec<f32>, EditorHostResponse> {
    let value = match object {
        Some(fields) => fields.get(name),
        None => request.arguments.get(name),
    }
    .ok_or_else(|| {
        EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Route '{}' requires argument '{name}'.", request.api),
        )
    })?;
    match value {
        EditorHostValue::List(values) => values
            .iter()
            .map(|value| {
                value.as_f64().map(|value| value as f32).ok_or_else(|| {
                    EditorHostResponse::error(
                        EditorHostErrorKind::InvalidArguments,
                        format!(
                            "Route '{}' requires numeric values in argument '{name}'.",
                            request.api
                        ),
                    )
                })
            })
            .collect(),
        EditorHostValue::String(value) => value
            .split(',')
            .map(str::trim)
            .map(|part| {
                part.parse::<f32>().map_err(|err| {
                    EditorHostResponse::error(
                        EditorHostErrorKind::InvalidArguments,
                        format!(
                            "Route '{}' has invalid numeric value in argument '{name}': {err}.",
                            request.api
                        ),
                    )
                })
            })
            .collect(),
        _ => Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!(
                "Route '{}' requires argument '{name}' to be a number list or comma-separated string.",
                request.api
            ),
        )),
    }
}
