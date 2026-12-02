//! Parsing, formatting, TOML conversion, and validation across all 11 `ZoneValueKind`s.

use std::path::Path;

use acacia_asset::ProjectImportStore;
use acacia_core::{AssetId, Color};
use acacia_zone::{ZoneFieldSchema, ZoneFieldValue, ZoneRange, ZoneValueKind};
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

/// Encodes a [`ZoneFieldValue`] via `acacia_binary::to_value` into `toml_edit::Value`.
pub fn zone_field_value_to_toml_edit(value: &ZoneFieldValue) -> Result<toml_edit::Value, String> {
    let encoded = match value {
        ZoneFieldValue::Bool(v) => acacia_binary::to_value(v),
        ZoneFieldValue::I32(v) | ZoneFieldValue::Enum(v) => acacia_binary::to_value(v),
        ZoneFieldValue::U32(v) => acacia_binary::to_value(v),
        ZoneFieldValue::F32(v) => acacia_binary::to_value(v),
        ZoneFieldValue::Vec2(v) => acacia_binary::to_value(v),
        ZoneFieldValue::Vec3(v) => acacia_binary::to_value(v),
        ZoneFieldValue::Vec4(v) => acacia_binary::to_value(v),
        ZoneFieldValue::Color(v) => acacia_binary::to_value(v),
        ZoneFieldValue::AssetReference(v) => acacia_binary::to_value(v),
        ZoneFieldValue::NameReference(v) => acacia_binary::to_value(v),
    }
    .map_err(|err| err.to_string())?;
    Ok(binary_value_to_toml_edit(&encoded))
}

/// Formats a [`ZoneFieldValue`] for inspector display and editable row inputs.
pub fn format_field_display(schema: &ZoneFieldSchema, value: &ZoneFieldValue) -> String {
    match value {
        ZoneFieldValue::Bool(v) => v.to_string(),
        ZoneFieldValue::I32(v) => v.to_string(),
        ZoneFieldValue::U32(v) => v.to_string(),
        ZoneFieldValue::F32(v) => format_scalar(*v),
        ZoneFieldValue::Vec2(v) => format!("{}, {}", format_scalar(v.x), format_scalar(v.y)),
        ZoneFieldValue::Vec3(v) => {
            format!("{}, {}, {}", format_scalar(v.x), format_scalar(v.y), format_scalar(v.z))
        }
        ZoneFieldValue::Vec4(v) => format!(
            "{}, {}, {}, {}",
            format_scalar(v.x),
            format_scalar(v.y),
            format_scalar(v.z),
            format_scalar(v.w)
        ),
        ZoneFieldValue::Color(c) => format!(
            "{}, {}, {}, {}",
            format_scalar(c.r),
            format_scalar(c.g),
            format_scalar(c.b),
            format_scalar(c.a)
        ),
        ZoneFieldValue::Enum(raw) => schema
            .enum_values
            .iter()
            .find(|choice| choice.value == *raw)
            .map(|choice| choice.name.clone())
            .unwrap_or_else(|| raw.to_string()),
        ZoneFieldValue::AssetReference(id) => {
            if *id == AssetId::NIL {
                String::new()
            } else {
                id.to_string()
            }
        }
        ZoneFieldValue::NameReference(name) => name.clone(),
    }
}

/// Formats a field label paired with its optional `units` suffix.
pub fn field_display_label(schema: &ZoneFieldSchema) -> String {
    if schema.units.is_empty() {
        schema.label.clone()
    } else {
        format!("{} ({})", schema.label, schema.units)
    }
}

/// Parses `raw` according to `schema` (`value_kind`, `range`, `enum_values`, `asset_type`, and finiteness).
pub fn parse_and_validate_field_value(
    schema: &ZoneFieldSchema,
    raw: &str,
    project_dir: Option<&Path>,
) -> Result<ZoneFieldValue, String> {
    let trimmed = raw.trim();
    match schema.value_kind {
        ZoneValueKind::Bool => parse_bool(trimmed).map(ZoneFieldValue::Bool),
        ZoneValueKind::I32 => {
            let value = trimmed
                .parse::<i32>()
                .map_err(|_| format!("invalid integer '{trimmed}' for '{}'", schema.name))?;
            check_range(schema, f64::from(value))?;
            Ok(ZoneFieldValue::I32(value))
        }
        ZoneValueKind::U32 => {
            let value = trimmed
                .parse::<u32>()
                .map_err(|_| format!("invalid unsigned integer '{trimmed}' for '{}'", schema.name))?;
            check_range(schema, f64::from(value))?;
            Ok(ZoneFieldValue::U32(value))
        }
        ZoneValueKind::F32 => {
            let value = parse_finite_f32(trimmed, &schema.name)?;
            check_range(schema, f64::from(value))?;
            Ok(ZoneFieldValue::F32(value))
        }
        ZoneValueKind::Vec2 => {
            let [x, y] = parse_float_tuple::<2>(trimmed, &schema.name)?;
            check_range(schema, f64::from(x))?;
            check_range(schema, f64::from(y))?;
            Ok(ZoneFieldValue::Vec2(Vec2::new(x, y)))
        }
        ZoneValueKind::Vec3 => {
            let [x, y, z] = parse_float_tuple::<3>(trimmed, &schema.name)?;
            for component in [x, y, z] {
                check_range(schema, f64::from(component))?;
            }
            Ok(ZoneFieldValue::Vec3(Vec3::new(x, y, z)))
        }
        ZoneValueKind::Vec4 => {
            let [x, y, z, w] = parse_float_tuple::<4>(trimmed, &schema.name)?;
            for component in [x, y, z, w] {
                check_range(schema, f64::from(component))?;
            }
            Ok(ZoneFieldValue::Vec4(Vec4::new(x, y, z, w)))
        }
        ZoneValueKind::Color => {
            let color = parse_color(trimmed, &schema.name)?;
            for channel in [color.r, color.g, color.b, color.a] {
                check_range(schema, f64::from(channel))?;
            }
            Ok(ZoneFieldValue::Color(color))
        }
        ZoneValueKind::Enum => parse_enum(schema, trimmed).map(ZoneFieldValue::Enum),
        ZoneValueKind::AssetReference => {
            parse_asset_ref(schema, trimmed, project_dir).map(ZoneFieldValue::AssetReference)
        }
        ZoneValueKind::NameReference => {
            if raw.chars().any(char::is_control) {
                return Err(format!("control characters are not allowed in '{}'", schema.name));
            }
            Ok(ZoneFieldValue::NameReference(raw.to_string()))
        }
    }
}

/// Validates an already-decoded [`ZoneFieldValue`] against `schema` and `project_dir`.
pub fn validate_field_value(
    schema: &ZoneFieldSchema,
    value: &ZoneFieldValue,
    project_dir: Option<&Path>,
) -> Result<(), String> {
    let actual_kind = value_kind_of(value);
    if actual_kind != schema.value_kind {
        return Err(format!(
            "field '{}' expected {:?} value, got {:?}",
            schema.name, schema.value_kind, actual_kind
        ));
    }
    match value {
        ZoneFieldValue::Bool(_) | ZoneFieldValue::NameReference(_) => Ok(()),
        ZoneFieldValue::I32(v) => check_range(schema, f64::from(*v)),
        ZoneFieldValue::U32(v) => check_range(schema, f64::from(*v)),
        ZoneFieldValue::F32(v) => {
            if !v.is_finite() {
                return Err(format!("field '{}' must be finite", schema.name));
            }
            check_range(schema, f64::from(*v))
        }
        ZoneFieldValue::Vec2(v) => validate_floats(schema, &[v.x, v.y]),
        ZoneFieldValue::Vec3(v) => validate_floats(schema, &[v.x, v.y, v.z]),
        ZoneFieldValue::Vec4(v) => validate_floats(schema, &[v.x, v.y, v.z, v.w]),
        ZoneFieldValue::Color(c) => validate_floats(schema, &[c.r, c.g, c.b, c.a]),
        ZoneFieldValue::Enum(discriminant) => {
            if schema.enum_values.iter().any(|choice| choice.value == *discriminant) {
                Ok(())
            } else {
                Err(format!(
                    "enum value {discriminant} is not in domain for '{}'",
                    schema.name
                ))
            }
        }
        ZoneFieldValue::AssetReference(id) => validate_asset_ref(schema, *id, project_dir),
    }
}

fn value_kind_of(value: &ZoneFieldValue) -> ZoneValueKind {
    match value {
        ZoneFieldValue::Bool(_) => ZoneValueKind::Bool,
        ZoneFieldValue::I32(_) => ZoneValueKind::I32,
        ZoneFieldValue::U32(_) => ZoneValueKind::U32,
        ZoneFieldValue::F32(_) => ZoneValueKind::F32,
        ZoneFieldValue::Vec2(_) => ZoneValueKind::Vec2,
        ZoneFieldValue::Vec3(_) => ZoneValueKind::Vec3,
        ZoneFieldValue::Vec4(_) => ZoneValueKind::Vec4,
        ZoneFieldValue::Color(_) => ZoneValueKind::Color,
        ZoneFieldValue::Enum(_) => ZoneValueKind::Enum,
        ZoneFieldValue::AssetReference(_) => ZoneValueKind::AssetReference,
        ZoneFieldValue::NameReference(_) => ZoneValueKind::NameReference,
    }
}

fn validate_floats(schema: &ZoneFieldSchema, values: &[f32]) -> Result<(), String> {
    for &value in values {
        if !value.is_finite() {
            return Err(format!("field '{}' must have finite components", schema.name));
        }
        check_range(schema, f64::from(value))?;
    }
    Ok(())
}

fn check_range(schema: &ZoneFieldSchema, value: f64) -> Result<(), String> {
    let Some(ZoneRange { min, max }) = schema.range else {
        return Ok(());
    };
    if let Some(low) = min
        && value < low
    {
        return Err(format!("{} value {value} is below minimum {low}", schema.name));
    }
    if let Some(high) = max
        && value > high
    {
        return Err(format!("{} value {value} exceeds maximum {high}", schema.name));
    }
    Ok(())
}

fn parse_bool(raw: &str) -> Result<bool, String> {
    if raw.eq_ignore_ascii_case("true") {
        Ok(true)
    } else if raw.eq_ignore_ascii_case("false") {
        Ok(false)
    } else {
        Err(format!("invalid boolean '{raw}'; expected true or false"))
    }
}

fn parse_finite_f32(raw: &str, field: &str) -> Result<f32, String> {
    let value = raw
        .parse::<f32>()
        .map_err(|_| format!("invalid float '{raw}' for '{field}'"))?;
    if !value.is_finite() {
        return Err(format!("non-finite float '{raw}' is not allowed for '{field}'"));
    }
    Ok(value)
}

fn parse_float_tuple<const N: usize>(raw: &str, field: &str) -> Result<[f32; N], String> {
    let inner = raw.trim().trim_start_matches('[').trim_end_matches(']');
    let parts: Vec<&str> = inner.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
    if parts.len() != N {
        return Err(format!(
            "expected {N} comma-separated numbers for '{field}', got '{}'",
            raw
        ));
    }
    let mut out = [0.0f32; N];
    for (dst, part) in out.iter_mut().zip(parts) {
        *dst = parse_finite_f32(part, field)?;
    }
    Ok(out)
}

fn parse_color(raw: &str, field: &str) -> Result<Color, String> {
    if let Some(hex) = raw.strip_prefix('#') {
        let parse_byte = |slice: &str| {
            u8::from_str_radix(slice, 16)
                .map(|b| f32::from(b) / 255.0)
                .map_err(|_| format!("invalid hex color '{raw}' for '{field}'"))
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
            _ => Err(format!("invalid hex color '{raw}' for '{field}'")),
        };
    }
    let [r, g, b, a] = parse_float_tuple::<4>(raw, field)?;
    Ok(Color::new(r, g, b, a))
}

fn parse_enum(schema: &ZoneFieldSchema, raw: &str) -> Result<i32, String> {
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
    let valid: Vec<&str> = schema.enum_values.iter().map(|c| c.name.as_str()).collect();
    Err(format!(
        "invalid enum value '{raw}' for '{}'; expected one of {:?}",
        schema.name, valid
    ))
}

fn parse_asset_ref(schema: &ZoneFieldSchema, raw: &str, project_dir: Option<&Path>) -> Result<AssetId, String> {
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
        return Err(format!("invalid asset reference '{raw}' for '{}'", schema.name));
    };
    validate_asset_ref(schema, resolved, project_dir)?;
    Ok(resolved)
}

fn validate_asset_ref(schema: &ZoneFieldSchema, id: AssetId, project_dir: Option<&Path>) -> Result<(), String> {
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
            return Err(format!(
                "asset '{id}' has type '{}', expected '{expected_type}' for '{}'",
                entry.type_name(),
                schema.name
            ));
        }
        return Ok(());
    }
    if !registry.all_entries().is_empty() {
        return Err(format!(
            "asset '{id}' was not found in the project registry (expected '{expected_type}')"
        ));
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
