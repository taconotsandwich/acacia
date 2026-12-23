use std::collections::BTreeMap;
use std::fmt::Display;
use std::ops::RangeInclusive;

use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue};

#[path = "route_args/render.rs"]
mod render;

pub(crate) use render::optional_color_arg;

pub fn string_arg(request: &EditorHostRequest, name: &str) -> Result<String, EditorHostResponse> {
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

pub fn string_args<const N: usize>(
    request: &EditorHostRequest,
    names: [&str; N],
) -> Result<[String; N], EditorHostResponse> {
    let mut values = Vec::with_capacity(N);
    for name in names {
        values.push(string_arg(request, name)?);
    }
    Ok(values.try_into().expect("string_args preserves length N"))
}

pub(crate) fn object_arg<'a>(
    request: &'a EditorHostRequest,
    name: &str,
) -> Result<&'a BTreeMap<String, EditorHostValue>, EditorHostResponse> {
    request.arguments.get(name).and_then(object_field).ok_or_else(|| {
        EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Route '{}' requires object argument '{name}'.", request.api),
        )
    })
}

pub(crate) fn no_world_document_response() -> EditorHostResponse {
    EditorHostResponse::error(EditorHostErrorKind::State, "No world document is loaded.")
}

pub fn optional_string_arg(request: &EditorHostRequest, name: &str) -> Option<String> {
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
            format!("Route '{}' requires object argument 'options'.", request.api),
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
                format!("Route '{}' received unknown asset refresh mode '{mode}'.", request.api),
            ));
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
pub fn request_number(request: &EditorHostRequest, name: &str) -> Option<f64> {
    request.arguments.get(name).and_then(host_number)
}

/// Read a host value as an integer of type `T`, exactly: an `I64` or `U64`
/// that `T` holds, or an `F64` that is a whole number `T` holds. Anything
/// else is `None`, so a negative value for an unsigned `T`, a fraction, a
/// non-finite or out-of-range number is never wrapped, truncated or
/// saturated into range.
pub(crate) fn host_integer<T>(value: &EditorHostValue) -> Option<T>
where
    T: TryFrom<i64> + TryFrom<u64>,
{
    match value {
        EditorHostValue::I64(value) => <T as TryFrom<i64>>::try_from(*value).ok(),
        EditorHostValue::U64(value) => <T as TryFrom<u64>>::try_from(*value).ok(),
        // `fract` is NaN for a non-finite value, so only finite whole numbers
        // pass. `i64::MIN as f64` is exactly -2^63 and `u64::MAX as f64` rounds
        // to 2^64, so each cast below is exact inside those bounds.
        EditorHostValue::F64(value) if value.fract() == 0.0 && (i64::MIN as f64..u64::MAX as f64).contains(value) => {
            if *value < 0.0 {
                <T as TryFrom<i64>>::try_from(*value as i64).ok()
            } else {
                <T as TryFrom<u64>>::try_from(*value as u64).ok()
            }
        }
        _ => None,
    }
}

/// Read integer argument `name` as a `T`, exactly as [`host_integer`] reads
/// it. A missing argument and one `T` cannot hold exactly are refused alike.
pub fn integer_arg<T>(request: &EditorHostRequest, name: &str) -> Result<T, EditorHostResponse>
where
    T: TryFrom<i64> + TryFrom<u64>,
{
    optional_integer_arg(request, name)?.ok_or_else(|| integer_arg_refusal::<T>(request, name))
}

/// Read integer argument `name` as a `T`, exactly as [`host_integer`] reads
/// it, or `None` when the request leaves it out or passes null.
pub(crate) fn optional_integer_arg<T>(request: &EditorHostRequest, name: &str) -> Result<Option<T>, EditorHostResponse>
where
    T: TryFrom<i64> + TryFrom<u64>,
{
    match request.arguments.get(name) {
        None | Some(EditorHostValue::Null) => Ok(None),
        Some(value) => host_integer(value)
            .map(Some)
            .ok_or_else(|| integer_arg_refusal::<T>(request, name)),
    }
}

/// Read integer argument `name` as a `T` inside `range`, exactly as
/// [`host_integer`] reads it, or `None` when the request leaves it out or
/// passes null. A value outside `range` is refused, never moved into it.
pub(crate) fn optional_integer_arg_in<T>(
    request: &EditorHostRequest,
    name: &str,
    range: RangeInclusive<T>,
) -> Result<Option<T>, EditorHostResponse>
where
    T: TryFrom<i64> + TryFrom<u64> + PartialOrd + Display,
{
    match optional_integer_arg::<T>(request, name) {
        Ok(None) => Ok(None),
        Ok(Some(value)) if range.contains(&value) => Ok(Some(value)),
        _ => Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!(
                "Route '{}' requires argument '{name}' to be a whole number from {} to {}.",
                request.api,
                range.start(),
                range.end()
            ),
        )),
    }
}

fn integer_arg_refusal<T>(request: &EditorHostRequest, name: &str) -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::InvalidArguments,
        format!(
            "Route '{}' requires argument '{name}' to be a whole number that fits {}.",
            request.api,
            std::any::type_name::<T>()
        ),
    )
}

pub(crate) fn list_string_arg(request: &EditorHostRequest, name: &str) -> Result<Vec<String>, EditorHostResponse> {
    let Some(EditorHostValue::List(values)) = request.arguments.get(name) else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Route '{}' requires string list argument '{name}'.", request.api),
        ));
    };
    values
        .iter()
        .map(|value| {
            value.as_str().map(str::to_string).ok_or_else(|| {
                EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    format!("Route '{}' requires every '{name}' item to be a string.", request.api),
                )
            })
        })
        .collect()
}

pub(crate) fn bool_arg(request: &EditorHostRequest, name: &str) -> Result<bool, EditorHostResponse> {
    request
        .arguments
        .get(name)
        .and_then(EditorHostValue::as_bool)
        .ok_or_else(|| {
            EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!("Route '{}' requires boolean argument '{name}'.", request.api),
            )
        })
}

pub(crate) fn object_string_field(fields: &BTreeMap<String, EditorHostValue>, name: &str) -> Option<String> {
    fields.get(name).and_then(EditorHostValue::as_str).map(str::to_string)
}

pub(crate) fn object_list_string_field(fields: &BTreeMap<String, EditorHostValue>, name: &str) -> Option<Vec<String>> {
    let EditorHostValue::List(values) = fields.get(name)? else {
        return None;
    };
    values.iter().map(|value| value.as_str().map(str::to_string)).collect()
}

pub(crate) fn object_bool_field(fields: &BTreeMap<String, EditorHostValue>, name: &str) -> Option<bool> {
    fields.get(name).and_then(EditorHostValue::as_bool)
}

pub(crate) fn object_field(value: &EditorHostValue) -> Option<&BTreeMap<String, EditorHostValue>> {
    match value {
        EditorHostValue::Object(fields) => Some(fields),
        _ => None,
    }
}

pub fn vec2_arg(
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

pub fn f32_arg(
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
                format!("Route '{}' requires argument '{name}' to be a number.", request.api),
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
                        format!("Route '{}' requires numeric values in argument '{name}'.", request.api),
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
