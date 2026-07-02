use std::{collections::BTreeMap, path::PathBuf};

use super::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue};

#[cfg(any(
    feature = "editor-package-acacia-render",
    feature = "editor-package-acacia-render3d"
))]
#[path = "route_args/render.rs"]
mod render;

#[cfg(feature = "editor-package-acacia-render3d")]
pub(crate) use render::{
    host_vec3, parse_bake_directional_lights, parse_bake_point_lights, vec3_value,
};
#[cfg(feature = "editor-package-acacia-render")]
pub(crate) use render::{host_vec4, optional_color_arg};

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
