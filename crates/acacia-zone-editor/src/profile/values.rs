//! Parsing, formatting, TOML conversion, and validation across all 11 `SettingValueKind`s.

use std::path::Path;

use acacia_asset::ProjectImportStore;
use acacia_core::{AssetId, Color};
use acacia_core::{SettingField, SettingRange, SettingValue, SettingValueKind};
use glam::{Vec2, Vec3, Vec4};

/// Converts an [`acacia_binary::Value`] into a [`toml_edit::Value`] matching
/// `acacia-zone`'s canonical `acacia_binary` serialization layout.
pub fn binary_value_to_toml_edit(value: &acacia_binary::Value) -> toml_edit::Value {
    match value {
        acacia_binary::Value::Boolean(v) => toml_edit::Value::from(*v),
        acacia_binary::Value::Integer(v) => toml_edit::Value::from(*v),
        acacia_binary::Value::Float(v) => toml_edit::Value::from(*v),
        acacia_binary::Value::String(v) | acacia_binary::Value::Datetime(v) => toml_edit::Value::from(v.as_str()),
        acacia_binary::Value::Array(items) => {
            let mut array = toml_edit::Array::new();
            for item in items {
                array.push(binary_value_to_toml_edit(item));
            }
            toml_edit::Value::Array(array)
        }
        acacia_binary::Value::Table(entries) => {
            let mut table = toml_edit::InlineTable::new();
            for (key, item) in entries {
                table.insert(key, binary_value_to_toml_edit(item));
            }
            toml_edit::Value::InlineTable(table)
        }
    }
}

/// Failure parsing, validating, or converting a zone profile field value.
#[derive(Debug, thiserror::Error)]
pub enum ZoneFieldValueError {
    #[error(transparent)]
    Encode(#[from] acacia_binary::ValueError),
    #[error("invalid boolean '{raw}'; expected true or false")]
    InvalidBool { raw: String },
    #[error("invalid integer '{raw}' for '{field}'")]
    InvalidInteger {
        field: String,
        raw: String,
        #[source]
        source: std::num::ParseIntError,
    },
    #[error("invalid unsigned integer '{raw}' for '{field}'")]
    InvalidUnsignedInteger {
        field: String,
        raw: String,
        #[source]
        source: std::num::ParseIntError,
    },
    #[error("invalid float '{raw}' for '{field}'")]
    InvalidFloat {
        field: String,
        raw: String,
        #[source]
        source: std::num::ParseFloatError,
    },
    #[error("non-finite float '{raw}' is not allowed for '{field}'")]
    NonFiniteFloat { field: String, raw: String },
    #[error("expected {expected} comma-separated numbers for '{field}', got '{raw}'")]
    ExpectedFloatTuple {
        field: String,
        expected: usize,
        raw: String,
    },
    #[error("invalid hex color '{raw}' for '{field}'")]
    InvalidHexColor { field: String, raw: String },
    #[error("invalid enum value '{raw}' for '{field}'; expected one of {valid:?}")]
    InvalidEnum {
        field: String,
        raw: String,
        valid: Vec<String>,
    },
    #[error("control characters are not allowed in '{field}'")]
    ControlCharacters { field: String },
    #[error("invalid asset reference '{raw}' for '{field}'")]
    InvalidAssetReference { field: String, raw: String },
    #[error("field '{field}' expected {expected:?} value, got {actual:?}")]
    TypeMismatch {
        field: String,
        expected: SettingValueKind,
        actual: SettingValueKind,
    },
    #[error("field '{field}' must be finite")]
    NonFiniteField { field: String },
    #[error("field '{field}' must have finite components")]
    NonFiniteComponents { field: String },
    #[error("{field} value {value} is below minimum {min}")]
    BelowMinimum { field: String, value: f64, min: f64 },
    #[error("{field} value {value} exceeds maximum {max}")]
    ExceedsMaximum { field: String, value: f64, max: f64 },
    #[error("enum value {discriminant} is not in domain for '{field}'")]
    EnumOutOfDomain { field: String, discriminant: i32 },
    #[error("asset '{id}' has type '{actual_type}', expected '{expected_type}' for '{field}'")]
    AssetTypeMismatch {
        field: String,
        id: AssetId,
        actual_type: String,
        expected_type: String,
    },
    #[error("asset '{id}' was not found in the project registry (expected '{expected_type}')")]
    AssetNotFound { id: AssetId, expected_type: String },
}

/// Encodes a [`SettingValue`] via `acacia_binary::to_value` into `toml_edit::Value`.
pub fn zone_field_value_to_toml_edit(value: &SettingValue) -> Result<toml_edit::Value, ZoneFieldValueError> {
    let encoded = match value {
        SettingValue::Bool(v) => acacia_binary::to_value(v),
        SettingValue::I32(v) | SettingValue::Enum(v) => acacia_binary::to_value(v),
        SettingValue::U32(v) => acacia_binary::to_value(v),
        SettingValue::F32(v) => acacia_binary::to_value(v),
        SettingValue::Vec2(v) => acacia_binary::to_value(v),
        SettingValue::Vec3(v) => acacia_binary::to_value(v),
        SettingValue::Vec4(v) => acacia_binary::to_value(v),
        SettingValue::Color(v) => acacia_binary::to_value(v),
        SettingValue::AssetReference(v) => acacia_binary::to_value(v),
        SettingValue::NameReference(v) => acacia_binary::to_value(v),
    }?;
    Ok(binary_value_to_toml_edit(&encoded))
}

/// Formats a [`SettingValue`] for inspector display and editable row inputs.
pub fn format_field_display(schema: &SettingField, value: &SettingValue) -> String {
    match value {
        SettingValue::Bool(v) => v.to_string(),
        SettingValue::I32(v) => v.to_string(),
        SettingValue::U32(v) => v.to_string(),
        SettingValue::F32(v) => format_scalar(*v),
        SettingValue::Vec2(v) => format!("{}, {}", format_scalar(v.x), format_scalar(v.y)),
        SettingValue::Vec3(v) => {
            format!("{}, {}, {}", format_scalar(v.x), format_scalar(v.y), format_scalar(v.z))
        }
        SettingValue::Vec4(v) => format!(
            "{}, {}, {}, {}",
            format_scalar(v.x),
            format_scalar(v.y),
            format_scalar(v.z),
            format_scalar(v.w)
        ),
        SettingValue::Color(c) => format!(
            "{}, {}, {}, {}",
            format_scalar(c.r),
            format_scalar(c.g),
            format_scalar(c.b),
            format_scalar(c.a)
        ),
        SettingValue::Enum(raw) => schema
            .enum_values
            .iter()
            .find(|choice| choice.value == *raw)
            .map(|choice| choice.name.clone())
            .unwrap_or_else(|| raw.to_string()),
        SettingValue::AssetReference(id) => {
            if *id == AssetId::NIL {
                String::new()
            } else {
                id.to_string()
            }
        }
        SettingValue::NameReference(name) => name.clone(),
    }
}

/// Formats a field label paired with its optional `units` suffix.
pub fn field_display_label(schema: &SettingField) -> String {
    if schema.units.is_empty() {
        schema.label.clone()
    } else {
        format!("{} ({})", schema.label, schema.units)
    }
}

/// Parses `raw` according to `schema` (`value_kind`, `range`, `enum_values`, `asset_type`, and finiteness).
pub fn parse_and_validate_field_value(
    schema: &SettingField,
    raw: &str,
    project_dir: Option<&Path>,
) -> Result<SettingValue, ZoneFieldValueError> {
    let trimmed = raw.trim();
    match schema.value_kind {
        SettingValueKind::Bool => parse_bool(trimmed).map(SettingValue::Bool),
        SettingValueKind::I32 => {
            let value = trimmed
                .parse::<i32>()
                .map_err(|source| ZoneFieldValueError::InvalidInteger {
                    field: schema.name.clone(),
                    raw: trimmed.to_owned(),
                    source,
                })?;
            check_range(schema, f64::from(value))?;
            Ok(SettingValue::I32(value))
        }
        SettingValueKind::U32 => {
            let value = trimmed
                .parse::<u32>()
                .map_err(|source| ZoneFieldValueError::InvalidUnsignedInteger {
                    field: schema.name.clone(),
                    raw: trimmed.to_owned(),
                    source,
                })?;
            check_range(schema, f64::from(value))?;
            Ok(SettingValue::U32(value))
        }
        SettingValueKind::F32 => {
            let value = parse_finite_f32(trimmed, &schema.name)?;
            check_range(schema, f64::from(value))?;
            Ok(SettingValue::F32(value))
        }
        SettingValueKind::Vec2 => {
            let [x, y] = parse_float_tuple::<2>(trimmed, &schema.name)?;
            check_range(schema, f64::from(x))?;
            check_range(schema, f64::from(y))?;
            Ok(SettingValue::Vec2(Vec2::new(x, y)))
        }
        SettingValueKind::Vec3 => {
            let [x, y, z] = parse_float_tuple::<3>(trimmed, &schema.name)?;
            for component in [x, y, z] {
                check_range(schema, f64::from(component))?;
            }
            Ok(SettingValue::Vec3(Vec3::new(x, y, z)))
        }
        SettingValueKind::Vec4 => {
            let [x, y, z, w] = parse_float_tuple::<4>(trimmed, &schema.name)?;
            for component in [x, y, z, w] {
                check_range(schema, f64::from(component))?;
            }
            Ok(SettingValue::Vec4(Vec4::new(x, y, z, w)))
        }
        SettingValueKind::Color => {
            let color = parse_color(trimmed, &schema.name)?;
            for channel in [color.r, color.g, color.b, color.a] {
                check_range(schema, f64::from(channel))?;
            }
            Ok(SettingValue::Color(color))
        }
        SettingValueKind::Enum => parse_enum(schema, trimmed).map(SettingValue::Enum),
        SettingValueKind::AssetReference => {
            parse_asset_ref(schema, trimmed, project_dir).map(SettingValue::AssetReference)
        }
        SettingValueKind::NameReference => {
            if raw.chars().any(char::is_control) {
                return Err(ZoneFieldValueError::ControlCharacters {
                    field: schema.name.clone(),
                });
            }
            Ok(SettingValue::NameReference(raw.to_string()))
        }
    }
}

/// Validates an already-decoded [`SettingValue`] against `schema` and `project_dir`.
pub fn validate_field_value(
    schema: &SettingField,
    value: &SettingValue,
    project_dir: Option<&Path>,
) -> Result<(), ZoneFieldValueError> {
    let actual_kind = value_kind_of(value);
    if actual_kind != schema.value_kind {
        return Err(ZoneFieldValueError::TypeMismatch {
            field: schema.name.clone(),
            expected: schema.value_kind,
            actual: actual_kind,
        });
    }
    match value {
        SettingValue::Bool(_) | SettingValue::NameReference(_) => Ok(()),
        SettingValue::I32(v) => check_range(schema, f64::from(*v)),
        SettingValue::U32(v) => check_range(schema, f64::from(*v)),
        SettingValue::F32(v) => {
            if !v.is_finite() {
                return Err(ZoneFieldValueError::NonFiniteField {
                    field: schema.name.clone(),
                });
            }
            check_range(schema, f64::from(*v))
        }
        SettingValue::Vec2(v) => validate_floats(schema, &[v.x, v.y]),
        SettingValue::Vec3(v) => validate_floats(schema, &[v.x, v.y, v.z]),
        SettingValue::Vec4(v) => validate_floats(schema, &[v.x, v.y, v.z, v.w]),
        SettingValue::Color(c) => validate_floats(schema, &[c.r, c.g, c.b, c.a]),
        SettingValue::Enum(discriminant) => {
            if schema.enum_values.iter().any(|choice| choice.value == *discriminant) {
                Ok(())
            } else {
                Err(ZoneFieldValueError::EnumOutOfDomain {
                    field: schema.name.clone(),
                    discriminant: *discriminant,
                })
            }
        }
        SettingValue::AssetReference(id) => validate_asset_ref(schema, *id, project_dir),
    }
}

fn value_kind_of(value: &SettingValue) -> SettingValueKind {
    match value {
        SettingValue::Bool(_) => SettingValueKind::Bool,
        SettingValue::I32(_) => SettingValueKind::I32,
        SettingValue::U32(_) => SettingValueKind::U32,
        SettingValue::F32(_) => SettingValueKind::F32,
        SettingValue::Vec2(_) => SettingValueKind::Vec2,
        SettingValue::Vec3(_) => SettingValueKind::Vec3,
        SettingValue::Vec4(_) => SettingValueKind::Vec4,
        SettingValue::Color(_) => SettingValueKind::Color,
        SettingValue::Enum(_) => SettingValueKind::Enum,
        SettingValue::AssetReference(_) => SettingValueKind::AssetReference,
        SettingValue::NameReference(_) => SettingValueKind::NameReference,
    }
}

fn validate_floats(schema: &SettingField, values: &[f32]) -> Result<(), ZoneFieldValueError> {
    for &value in values {
        if !value.is_finite() {
            return Err(ZoneFieldValueError::NonFiniteComponents {
                field: schema.name.clone(),
            });
        }
        check_range(schema, f64::from(value))?;
    }
    Ok(())
}

fn check_range(schema: &SettingField, value: f64) -> Result<(), ZoneFieldValueError> {
    let Some(SettingRange { min, max }) = schema.range else {
        return Ok(());
    };
    if let Some(low) = min
        && value < low
    {
        return Err(ZoneFieldValueError::BelowMinimum {
            field: schema.name.clone(),
            value,
            min: low,
        });
    }
    if let Some(high) = max
        && value > high
    {
        return Err(ZoneFieldValueError::ExceedsMaximum {
            field: schema.name.clone(),
            value,
            max: high,
        });
    }
    Ok(())
}

fn parse_bool(raw: &str) -> Result<bool, ZoneFieldValueError> {
    if raw.eq_ignore_ascii_case("true") {
        Ok(true)
    } else if raw.eq_ignore_ascii_case("false") {
        Ok(false)
    } else {
        Err(ZoneFieldValueError::InvalidBool { raw: raw.to_owned() })
    }
}

fn parse_finite_f32(raw: &str, field: &str) -> Result<f32, ZoneFieldValueError> {
    let value = raw.parse::<f32>().map_err(|source| ZoneFieldValueError::InvalidFloat {
        field: field.to_owned(),
        raw: raw.to_owned(),
        source,
    })?;
    if !value.is_finite() {
        return Err(ZoneFieldValueError::NonFiniteFloat {
            field: field.to_owned(),
            raw: raw.to_owned(),
        });
    }
    Ok(value)
}

fn parse_float_tuple<const N: usize>(raw: &str, field: &str) -> Result<[f32; N], ZoneFieldValueError> {
    let inner = raw.trim().trim_start_matches('[').trim_end_matches(']');
    let parts: Vec<&str> = inner.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
    if parts.len() != N {
        return Err(ZoneFieldValueError::ExpectedFloatTuple {
            field: field.to_owned(),
            expected: N,
            raw: raw.to_owned(),
        });
    }
    let mut out = [0.0f32; N];
    for (dst, part) in out.iter_mut().zip(parts) {
        *dst = parse_finite_f32(part, field)?;
    }
    Ok(out)
}

fn parse_color(raw: &str, field: &str) -> Result<Color, ZoneFieldValueError> {
    if let Some(hex) = raw.strip_prefix('#') {
        let parse_byte = |slice: &str| {
            u8::from_str_radix(slice, 16)
                .map(|b| f32::from(b) / 255.0)
                .map_err(|_| ZoneFieldValueError::InvalidHexColor {
                    field: field.to_owned(),
                    raw: raw.to_owned(),
                })
        };
        return match hex.len() {
            6 => Ok(Color::new(
                parse_byte(&hex[0..2])?,
                parse_byte(&hex[2..4])?,
                parse_byte(&hex[4..6])?,
                1.0,
            )),
            8 => Ok(Color::new(
                parse_byte(&hex[0..2])?,
                parse_byte(&hex[2..4])?,
                parse_byte(&hex[4..6])?,
                parse_byte(&hex[6..8])?,
            )),
            _ => Err(ZoneFieldValueError::InvalidHexColor {
                field: field.to_owned(),
                raw: raw.to_owned(),
            }),
        };
    }
    let [r, g, b, a] = parse_float_tuple::<4>(raw, field)?;
    Ok(Color::new(r, g, b, a))
}

fn parse_enum(schema: &SettingField, raw: &str) -> Result<i32, ZoneFieldValueError> {
    if let Some(choice) = schema
        .enum_values
        .iter()
        .find(|choice| choice.name == raw || choice.name.eq_ignore_ascii_case(raw))
    {
        return Ok(choice.value);
    }
    if let Ok(discriminant) = raw.parse::<i32>()
        && schema.enum_values.iter().any(|choice| choice.value == discriminant)
    {
        return Ok(discriminant);
    }
    let valid: Vec<String> = schema.enum_values.iter().map(|c| c.name.clone()).collect();
    Err(ZoneFieldValueError::InvalidEnum {
        field: schema.name.clone(),
        raw: raw.to_owned(),
        valid,
    })
}

fn parse_asset_ref(
    schema: &SettingField,
    raw: &str,
    project_dir: Option<&Path>,
) -> Result<AssetId, ZoneFieldValueError> {
    if raw.is_empty() || raw.eq_ignore_ascii_case("none") || raw.eq_ignore_ascii_case("nil") {
        return Ok(AssetId::NIL);
    }
    let resolved = if let Ok(id) = raw.parse::<AssetId>() {
        id
    } else if let Some(dir) = project_dir
        && let Ok(store) = ProjectImportStore::open_immutable(dir)
        && let Some(entry) = store
            .registry()
            .lookup_by_path(raw)
            .or_else(|| store.registry().lookup_by_path(raw.trim_start_matches("assets/")))
    {
        entry.id()
    } else {
        return Err(ZoneFieldValueError::InvalidAssetReference {
            field: schema.name.clone(),
            raw: raw.to_owned(),
        });
    };
    validate_asset_ref(schema, resolved, project_dir)?;
    Ok(resolved)
}

fn validate_asset_ref(
    schema: &SettingField,
    id: AssetId,
    project_dir: Option<&Path>,
) -> Result<(), ZoneFieldValueError> {
    if id == AssetId::NIL {
        return Ok(());
    }
    let Some(expected_type) = schema.asset_type.as_deref() else {
        return Ok(());
    };
    let Some(dir) = project_dir else {
        return Ok(());
    };
    let Ok(store) = ProjectImportStore::open_immutable(dir) else {
        return Ok(());
    };
    let registry = store.registry();
    if let Some(entry) = registry.lookup(id) {
        if entry.type_name() != expected_type {
            return Err(ZoneFieldValueError::AssetTypeMismatch {
                field: schema.name.clone(),
                id,
                actual_type: entry.type_name().to_owned(),
                expected_type: expected_type.to_owned(),
            });
        }
        return Ok(());
    }
    if !registry.all_entries().is_empty() {
        return Err(ZoneFieldValueError::AssetNotFound {
            id,
            expected_type: expected_type.to_owned(),
        });
    }
    Ok(())
}

fn format_scalar(value: f32) -> String {
    if (value - value.round()).abs() < 1e-6 && value.abs() < 1e6 {
        format!("{:.1}", value)
    } else {
        format!("{value}")
    }
}
