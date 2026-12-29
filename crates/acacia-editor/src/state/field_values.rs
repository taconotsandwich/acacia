use std::ops::RangeInclusive;

use acacia_api_desc::FieldType;

use super::EditorStateError;
use super::component_tables::enum_member_value;

pub(super) fn invalid_component_input(
    component: &str,
    field: &str,
    value: &str,
    message: impl Into<String>,
) -> EditorStateError {
    EditorStateError::InvalidComponentInput {
        component: component.to_string(),
        field: field.to_string(),
        value: value.to_string(),
        message: message.into(),
    }
}

/// Build an invalid-input error for a script field/array edit. Scripts and
/// components share the [`EditorStateError::InvalidComponentInput`] shape (the
/// inspector reports both the same way), so a script path/value problem reuses
/// it with the script key in the `component` slot.
pub(super) fn invalid_script_field(
    script: &str,
    field: &str,
    value: &str,
    message: impl Into<String>,
) -> EditorStateError {
    invalid_component_input(script, field, value, message)
}

pub(crate) fn parse_component_json_value(
    ty: &FieldType,
    value: &serde_json::Value,
    component: &str,
    field: &str,
) -> Result<acacia_binary::Value, EditorStateError> {
    match ty {
        FieldType::Array { element } => {
            let serde_json::Value::Array(items) = value else {
                return Err(invalid_component_input(
                    component,
                    field,
                    &value.to_string(),
                    "expected a JSON array",
                ));
            };
            items
                .iter()
                .enumerate()
                .map(|(index, item)| parse_component_json_value(element, item, component, &format!("{field}[{index}]")))
                .collect::<Result<Vec<_>, _>>()
                .map(acacia_binary::Value::Array)
        }
        FieldType::Table { fields } => {
            let serde_json::Value::Object(members) = value else {
                return Err(invalid_component_input(
                    component,
                    field,
                    &value.to_string(),
                    "expected a JSON object",
                ));
            };
            if let Some(unknown) = members
                .keys()
                .find(|name| !fields.iter().any(|candidate| &candidate.name == *name))
            {
                return Err(invalid_component_input(
                    component,
                    field,
                    &value.to_string(),
                    format!("Table has no field '{unknown}'."),
                ));
            }
            let mut table = acacia_binary::Table::new();
            for child in fields {
                if let Some(member) = members.get(&child.name) {
                    let stored = parse_component_json_value(
                        &child.ty,
                        member,
                        component,
                        &format!("{field}.{}", child.name),
                    )?;
                    table.insert(child.name.clone(), stored);
                }
            }
            Ok(acacia_binary::Value::Table(table))
        }
        FieldType::Vec2 | FieldType::Vec3 | FieldType::Vec4 | FieldType::Quat | FieldType::Color => {
            let serde_json::Value::Array(items) = value else {
                return Err(invalid_component_input(
                    component,
                    field,
                    &value.to_string(),
                    "expected a numeric array",
                ));
            };
            let parts = items
                .iter()
                .map(|item| {
                    item.as_f64()
                        .filter(|number| number.is_finite())
                        .map(|number| number.to_string())
                        .ok_or_else(|| {
                            invalid_component_input(component, field, &value.to_string(), "expected finite numbers")
                        })
                })
                .collect::<Result<Vec<_>, _>>()?;
            parse_component_field_value(ty, &parts.join(","), component, field)
        }
        _ => {
            let text = match value {
                serde_json::Value::String(text) => text.clone(),
                serde_json::Value::Bool(flag) => flag.to_string(),
                serde_json::Value::Number(number) => number.to_string(),
                serde_json::Value::Null => String::new(),
                other => {
                    return Err(invalid_component_input(
                        component,
                        field,
                        &other.to_string(),
                        "unexpected structured JSON for scalar field",
                    ));
                }
            };
            parse_component_field_value(ty, &text, component, field)
        }
    }
}

pub(crate) fn parse_component_field_value(
    ty: &FieldType,
    value: &str,
    component: &str,
    field: &str,
) -> Result<acacia_binary::Value, EditorStateError> {
    match ty {
        FieldType::Bool => match value.trim() {
            "true" => Ok(acacia_binary::Value::Boolean(true)),
            "false" => Ok(acacia_binary::Value::Boolean(false)),
            _ => Err(invalid_component_input(
                component,
                field,
                value,
                "expected 'true' or 'false'",
            )),
        },
        FieldType::I8 => parse_integer_in(i64::from(i8::MIN)..=i64::from(i8::MAX), value, component, field),
        FieldType::I16 => parse_integer_in(i64::from(i16::MIN)..=i64::from(i16::MAX), value, component, field),
        FieldType::I32 => parse_integer_in(i64::from(i32::MIN)..=i64::from(i32::MAX), value, component, field),
        FieldType::I64 => parse_integer_in(i64::MIN..=i64::MAX, value, component, field),
        FieldType::U8 => parse_integer_in(0..=i64::from(u8::MAX), value, component, field),
        FieldType::U16 => parse_integer_in(0..=i64::from(u16::MAX), value, component, field),
        FieldType::U32 => parse_integer_in(0..=i64::from(u32::MAX), value, component, field),
        FieldType::U64 => parse_u64(value, component, field),
        FieldType::F32 => parse_f32_checked(value)
            .map(acacia_binary::f32_to_value)
            .map_err(|message| invalid_component_input(component, field, value, message)),
        FieldType::F64 => value
            .trim()
            .parse::<f64>()
            .map(acacia_binary::Value::Float)
            .map_err(|err| invalid_component_input(component, field, value, err.to_string())),
        FieldType::String => Ok(acacia_binary::Value::String(value.to_string())),
        FieldType::Vec2 => parse_float_array(value, 2)
            .map(acacia_binary::Value::Array)
            .map_err(|message| invalid_component_input(component, field, value, message)),
        FieldType::Vec3 => parse_float_array(value, 3)
            .map(acacia_binary::Value::Array)
            .map_err(|message| invalid_component_input(component, field, value, message)),
        FieldType::Vec4 | FieldType::Quat => parse_float_array(value, 4)
            .map(acacia_binary::Value::Array)
            .map_err(|message| invalid_component_input(component, field, value, message)),
        FieldType::Color => {
            let parts = value
                .split([',', ' '])
                .filter(|part| !part.trim().is_empty())
                .collect::<Vec<_>>();
            if parts.len() != 3 && parts.len() != 4 {
                return Err(invalid_component_input(
                    component,
                    field,
                    value,
                    "expected 3 or 4 numeric color components",
                ));
            }
            let mut items = Vec::with_capacity(parts.len());
            for part in parts {
                let parsed = parse_f32_checked_or(part, "expected 3 or 4 numeric color components")
                    .map_err(|message| invalid_component_input(component, field, value, message))?;
                items.push(acacia_binary::f32_to_value(parsed));
            }
            Ok(acacia_binary::Value::Array(items))
        }
        FieldType::Enum { variants, values } => {
            let trimmed = value.trim();
            match variants.iter().position(|variant| variant == trimmed) {
                Some(index) => Ok(enum_member_value(variants, values, index)),
                None => Err(invalid_component_input(
                    component,
                    field,
                    value,
                    format!("expected one of: {}", variants.join(", ")),
                )),
            }
        }
        FieldType::AssetRef { .. } | FieldType::EntityRef | FieldType::ComponentRef { .. } => {
            Ok(acacia_binary::Value::String(value.trim().to_string()))
        }
        FieldType::Reference { .. } => Err(invalid_component_input(
            component,
            field,
            value,
            "reference fields require a RID/reference-table operation and cannot be edited inline",
        )),
        FieldType::Table { .. } | FieldType::Array { .. } | FieldType::Bytes | FieldType::Custom { .. } => Err(
            invalid_component_input(component, field, value, "this field type cannot be edited inline yet"),
        ),
    }
}

fn parse_u64(value: &str, component: &str, field: &str) -> Result<acacia_binary::Value, EditorStateError> {
    let trimmed = value.trim();
    match trimmed.parse::<u64>() {
        Ok(parsed) => Ok(acacia_binary::u64_to_value(parsed)),
        Err(_) if is_whole_number_text(trimmed) => Err(invalid_component_input(
            component,
            field,
            value,
            format!("expected a whole number from 0 to {}", u64::MAX),
        )),
        Err(err) => Err(invalid_component_input(component, field, value, err.to_string())),
    }
}

fn is_whole_number_text(trimmed: &str) -> bool {
    let digits = trimmed.strip_prefix(['+', '-']).unwrap_or(trimmed);
    !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
}

/// Parse a whole number for an integer field whose type holds `range`. The
/// stored value is an `i64` whatever the field's width, so a number outside
/// `range` is refused when it is written rather than stored for the field.
fn parse_integer_in(
    range: RangeInclusive<i64>,
    value: &str,
    component: &str,
    field: &str,
) -> Result<acacia_binary::Value, EditorStateError> {
    let trimmed = value.trim();
    let out_of_range = || {
        invalid_component_input(
            component,
            field,
            value,
            format!("expected a whole number from {} to {}", range.start(), range.end()),
        )
    };
    let parsed = match trimmed.parse::<i64>() {
        Ok(parsed) => parsed,
        Err(_) if is_whole_number_text(trimmed) => return Err(out_of_range()),
        Err(err) => return Err(invalid_component_input(component, field, value, err.to_string())),
    };
    if !range.contains(&parsed) {
        return Err(out_of_range());
    }
    Ok(acacia_binary::Value::Integer(parsed))
}

fn parse_f32_checked(text: &str) -> Result<f32, String> {
    let parsed = text.trim().parse::<f32>().map_err(|err| err.to_string())?;
    if !parsed.is_finite() {
        return Err(f32_range_error());
    }
    Ok(parsed)
}

fn parse_f32_checked_or(text: &str, syntax_message: &str) -> Result<f32, String> {
    let parsed = text.trim().parse::<f32>().map_err(|_| syntax_message.to_string())?;
    if !parsed.is_finite() {
        return Err(f32_range_error());
    }
    Ok(parsed)
}

pub(crate) fn f32_range_error() -> String {
    format!("expected a finite number from {:e} to {:e}", f32::MIN, f32::MAX)
}

fn parse_float_array(value: &str, n: usize) -> Result<Vec<acacia_binary::Value>, String> {
    let parts = value
        .split([',', ' '])
        .filter(|part| !part.trim().is_empty())
        .collect::<Vec<_>>();
    if parts.len() != n {
        return Err(format!("expected {n} numeric values"));
    }

    let mut items = Vec::with_capacity(n);
    for part in parts {
        let parsed = parse_f32_checked(part)?;
        items.push(acacia_binary::f32_to_value(parsed));
    }
    Ok(items)
}

fn invalid_script_field_value(script: &str, field: &str, value: &str, message: impl Into<String>) -> EditorStateError {
    EditorStateError::InvalidScriptFieldValue {
        script: script.to_string(),
        field: field.to_string(),
        value: value.to_string(),
        message: message.into(),
    }
}

/// Coerce an inline-edited string into a TOML value that matches `existing`'s
/// type. Scripts have no descriptor, so the previously serialized value is the
/// schema: the edit must round-trip to the same base type. Integer arrays stay
/// integer arrays (we never widen them to floats), and string fields keep the
/// raw text untrimmed. Read-only kinds (string/mixed arrays, tables, datetimes)
/// reject the edit because the inspector renders them non-editable.
pub(super) fn parse_script_field_value(
    existing: &acacia_binary::Value,
    value: &str,
    script: &str,
    field: &str,
) -> Result<acacia_binary::Value, EditorStateError> {
    match existing {
        acacia_binary::Value::Boolean(_) => match value.trim().to_ascii_lowercase().as_str() {
            "true" => Ok(acacia_binary::Value::Boolean(true)),
            "false" => Ok(acacia_binary::Value::Boolean(false)),
            _ => Err(invalid_script_field_value(
                script,
                field,
                value,
                "expected 'true' or 'false'",
            )),
        },
        acacia_binary::Value::Integer(_) => value
            .trim()
            .parse::<i64>()
            .map(acacia_binary::Value::Integer)
            .map_err(|err| invalid_script_field_value(script, field, value, err.to_string())),
        acacia_binary::Value::Float(_) => value
            .trim()
            .parse::<f64>()
            .map(acacia_binary::Value::Float)
            .map_err(|err| invalid_script_field_value(script, field, value, err.to_string())),
        acacia_binary::Value::String(_) => Ok(acacia_binary::Value::String(value.to_string())),
        // Editability must match the renderer: only a homogeneous, non-empty
        // numeric array is editable, and `is_numeric_array` is the single source
        // of truth for that. Within it, integer arrays stay integer.
        acacia_binary::Value::Array(items) if is_numeric_array(items) => {
            if items.iter().all(acacia_binary::Value::is_integer) {
                parse_script_int_array(value, script, field)
            } else {
                parse_script_float_array(value, script, field)
            }
        }
        acacia_binary::Value::Array(_) | acacia_binary::Value::Table(_) | acacia_binary::Value::Datetime(_) => Err(
            invalid_script_field_value(script, field, value, "this script field type cannot be edited inline"),
        ),
    }
}

fn parse_script_int_array(value: &str, script: &str, field: &str) -> Result<acacia_binary::Value, EditorStateError> {
    let mut items = Vec::new();
    for part in value.split([',', ' ']).filter(|part| !part.trim().is_empty()) {
        let parsed = part
            .trim()
            .parse::<i64>()
            .map_err(|err| invalid_script_field_value(script, field, value, err.to_string()))?;
        items.push(acacia_binary::Value::Integer(parsed));
    }
    Ok(acacia_binary::Value::Array(items))
}

fn parse_script_float_array(value: &str, script: &str, field: &str) -> Result<acacia_binary::Value, EditorStateError> {
    let mut items = Vec::new();
    for part in value.split([',', ' ']).filter(|part| !part.trim().is_empty()) {
        let parsed = part
            .trim()
            .parse::<f64>()
            .map_err(|err| invalid_script_field_value(script, field, value, err.to_string()))?;
        items.push(acacia_binary::Value::Float(parsed));
    }
    Ok(acacia_binary::Value::Array(items))
}

/// Whether every element of a TOML array is numeric and the array shares a
/// single numeric type: all integers or all floats. Empty and mixed arrays
/// return false, which keeps them read-only.
pub(super) fn is_numeric_array(items: &[acacia_binary::Value]) -> bool {
    if items.is_empty() {
        return false;
    }
    items.iter().all(|item| item.is_integer()) || items.iter().all(|item| item.is_float())
}
