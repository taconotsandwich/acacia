use std::collections::BTreeMap;

use serde_json::Value;

use super::{ObjectShape, PropertyValue, TiledObject};
use crate::tiled_map::TiledParseError;

fn parse_property_value(
    ptype: &str,
    pval: Option<&Value>,
) -> Result<PropertyValue, TiledParseError> {
    match ptype {
        "string" | "unset" => Ok(PropertyValue::String(property_string(pval)?)),
        "int" => Ok(PropertyValue::Int(property_i64(pval)?)),
        "float" => Ok(PropertyValue::Float(property_f64(pval)?)),
        "bool" => Ok(PropertyValue::Bool(property_bool(pval)?)),
        "file" => Ok(PropertyValue::File(property_string(pval)?)),
        "color" => Ok(PropertyValue::Color(property_string(pval)?)),
        "object" => Ok(PropertyValue::Object(property_u32(pval)?)),
        other => Err(TiledParseError::InvalidValue {
            field: "property.type".to_string(),
            value: other.to_string(),
        }),
    }
}

pub(crate) fn parse_object(v: &Value) -> Result<TiledObject, TiledParseError> {
    if let Some(value) = v.get("type") {
        return Err(TiledParseError::InvalidValue {
            field: "object.type".to_string(),
            value: value.to_string(),
        });
    }
    let id = required_u32(v, "id", "object.id")?;
    let name = optional_string(v, "name", "", "object.name")?;
    let class = optional_string(v, "class", "", "object.class")?;
    let x = optional_f64(v, "x", 0.0, "object.x")?;
    let y = optional_f64(v, "y", 0.0, "object.y")?;
    let width = optional_f64(v, "width", 0.0, "object.width")?;
    let height = optional_f64(v, "height", 0.0, "object.height")?;
    let rotation = optional_f64(v, "rotation", 0.0, "object.rotation")?;
    let visible = optional_bool(v, "visible", true, "object.visible")?;

    let shape = parse_object_shape(v)?;
    let properties = parse_properties(v.get("properties"))?;

    Ok(TiledObject {
        id,
        name,
        class,
        x,
        y,
        width,
        height,
        rotation,
        visible,
        shape,
        properties,
    })
}

fn parse_object_shape(v: &Value) -> Result<ObjectShape, TiledParseError> {
    if v.get("gid").is_some() {
        return Ok(ObjectShape::Tile {
            gid: required_u32(v, "gid", "object.gid")?,
        });
    }
    if optional_bool(v, "ellipse", false, "object.ellipse")? {
        return Ok(ObjectShape::Ellipse);
    }
    if optional_bool(v, "point", false, "object.point")? {
        return Ok(ObjectShape::Point);
    }
    if let Some(pts) = optional_array(v, "polygon", "object.polygon")? {
        return Ok(ObjectShape::Polygon {
            points: parse_point_list(pts)?,
        });
    }
    if let Some(pts) = optional_array(v, "polyline", "object.polyline")? {
        return Ok(ObjectShape::Polyline {
            points: parse_point_list(pts)?,
        });
    }
    Ok(ObjectShape::Rectangle)
}

fn parse_point_list(arr: &[Value]) -> Result<Vec<[f64; 2]>, TiledParseError> {
    arr.iter()
        .map(|pt| {
            let px = required_f64(pt, "x", "point.x")?;
            let py = required_f64(pt, "y", "point.y")?;
            Ok([px, py])
        })
        .collect()
}

pub(crate) fn parse_properties(
    v: Option<&Value>,
) -> Result<BTreeMap<String, PropertyValue>, TiledParseError> {
    let mut map = BTreeMap::new();
    let Some(value) = v else {
        return Ok(map);
    };
    let arr = value
        .as_array()
        .ok_or_else(|| TiledParseError::InvalidValue {
            field: "properties".to_string(),
            value: value.to_string(),
        })?;
    for prop in arr {
        let name = required_string(prop, "name", "property.name")?;
        let ptype = optional_string(prop, "type", "string", "property.type")?;
        let pval = prop.get("value");
        let value = parse_property_value(&ptype, pval)?;
        map.insert(name, value);
    }
    Ok(map)
}

fn invalid(field: &str, value: &Value) -> TiledParseError {
    TiledParseError::InvalidValue {
        field: field.to_string(),
        value: value.to_string(),
    }
}

fn required_string(value: &Value, key: &str, field: &str) -> Result<String, TiledParseError> {
    let value = value
        .get(key)
        .ok_or_else(|| TiledParseError::MissingField(field.to_string()))?;
    value
        .as_str()
        .map(ToString::to_string)
        .ok_or_else(|| invalid(field, value))
}

fn optional_string(
    value: &Value,
    key: &str,
    default: &str,
    field: &str,
) -> Result<String, TiledParseError> {
    match value.get(key) {
        None => Ok(default.to_string()),
        Some(value) => value
            .as_str()
            .map(ToString::to_string)
            .ok_or_else(|| invalid(field, value)),
    }
}

pub(crate) fn required_u32(value: &Value, key: &str, field: &str) -> Result<u32, TiledParseError> {
    let value = value
        .get(key)
        .ok_or_else(|| TiledParseError::MissingField(field.to_string()))?;
    value
        .as_u64()
        .and_then(|number| u32::try_from(number).ok())
        .ok_or_else(|| invalid(field, value))
}

fn required_f64(value: &Value, key: &str, field: &str) -> Result<f64, TiledParseError> {
    let value = value
        .get(key)
        .ok_or_else(|| TiledParseError::MissingField(field.to_string()))?;
    value.as_f64().ok_or_else(|| invalid(field, value))
}

fn optional_f64(
    value: &Value,
    key: &str,
    default: f64,
    field: &str,
) -> Result<f64, TiledParseError> {
    match value.get(key) {
        None => Ok(default),
        Some(value) => value.as_f64().ok_or_else(|| invalid(field, value)),
    }
}

fn optional_bool(
    value: &Value,
    key: &str,
    default: bool,
    field: &str,
) -> Result<bool, TiledParseError> {
    match value.get(key) {
        None => Ok(default),
        Some(value) => value.as_bool().ok_or_else(|| invalid(field, value)),
    }
}

pub(crate) fn optional_array<'a>(
    value: &'a Value,
    key: &str,
    field: &str,
) -> Result<Option<&'a Vec<Value>>, TiledParseError> {
    match value.get(key) {
        None => Ok(None),
        Some(value) => value
            .as_array()
            .map(Some)
            .ok_or_else(|| invalid(field, value)),
    }
}

fn property_string(value: Option<&Value>) -> Result<String, TiledParseError> {
    match value {
        None => Ok(String::new()),
        Some(value) => value
            .as_str()
            .map(ToString::to_string)
            .ok_or_else(|| invalid("property.value", value)),
    }
}

fn property_i64(value: Option<&Value>) -> Result<i64, TiledParseError> {
    match value {
        None => Ok(0),
        Some(value) => value
            .as_i64()
            .ok_or_else(|| invalid("property.value", value)),
    }
}

fn property_f64(value: Option<&Value>) -> Result<f64, TiledParseError> {
    match value {
        None => Ok(0.0),
        Some(value) => value
            .as_f64()
            .ok_or_else(|| invalid("property.value", value)),
    }
}

fn property_bool(value: Option<&Value>) -> Result<bool, TiledParseError> {
    match value {
        None => Ok(false),
        Some(value) => value
            .as_bool()
            .ok_or_else(|| invalid("property.value", value)),
    }
}

fn property_u32(value: Option<&Value>) -> Result<u32, TiledParseError> {
    match value {
        None => Ok(0),
        Some(value) => value
            .as_u64()
            .and_then(|number| u32::try_from(number).ok())
            .ok_or_else(|| invalid("property.value", value)),
    }
}
