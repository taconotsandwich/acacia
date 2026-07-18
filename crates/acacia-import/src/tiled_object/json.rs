use std::collections::BTreeMap;

use serde_json::Value;

use super::{ObjectShape, PropertyValue, TiledObject};
use crate::tiled_map::TiledParseError;

fn parse_property_value(
    ptype: &str,
    pval: Option<&Value>,
) -> Result<PropertyValue, TiledParseError> {
    match ptype {
        "string" | "unset" => Ok(PropertyValue::String(
            pval.and_then(|x| x.as_str()).unwrap_or("").to_string(),
        )),
        "int" => Ok(PropertyValue::Int(
            pval.and_then(|x| x.as_i64()).unwrap_or(0),
        )),
        "float" => Ok(PropertyValue::Float(
            pval.and_then(|x| x.as_f64()).unwrap_or(0.0),
        )),
        "bool" => Ok(PropertyValue::Bool(
            pval.and_then(|x| x.as_bool()).unwrap_or(false),
        )),
        "file" => Ok(PropertyValue::File(
            pval.and_then(|x| x.as_str()).unwrap_or("").to_string(),
        )),
        "color" => Ok(PropertyValue::Color(
            pval.and_then(|x| x.as_str()).unwrap_or("").to_string(),
        )),
        "object" => Ok(PropertyValue::Object(
            pval.and_then(|x| x.as_u64()).unwrap_or(0) as u32,
        )),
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
    let id = v.get("id").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
    let name = v
        .get("name")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let class = v
        .get("class")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let x = v.get("x").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let y = v.get("y").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let width = v.get("width").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let height = v.get("height").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let rotation = v.get("rotation").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let visible = v.get("visible").and_then(|x| x.as_bool()).unwrap_or(true);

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
    if let Some(gid) = v.get("gid").and_then(|x| x.as_u64()) {
        return Ok(ObjectShape::Tile { gid: gid as u32 });
    }
    if v.get("ellipse").and_then(|x| x.as_bool()).unwrap_or(false) {
        return Ok(ObjectShape::Ellipse);
    }
    if v.get("point").and_then(|x| x.as_bool()).unwrap_or(false) {
        return Ok(ObjectShape::Point);
    }
    if let Some(pts) = v.get("polygon").and_then(|x| x.as_array()) {
        return Ok(ObjectShape::Polygon {
            points: parse_point_list(pts)?,
        });
    }
    if let Some(pts) = v.get("polyline").and_then(|x| x.as_array()) {
        return Ok(ObjectShape::Polyline {
            points: parse_point_list(pts)?,
        });
    }
    Ok(ObjectShape::Rectangle)
}

fn parse_point_list(arr: &[Value]) -> Result<Vec<[f64; 2]>, TiledParseError> {
    arr.iter()
        .map(|pt| {
            let px = pt.get("x").and_then(|x| x.as_f64()).unwrap_or(0.0);
            let py = pt.get("y").and_then(|x| x.as_f64()).unwrap_or(0.0);
            Ok([px, py])
        })
        .collect()
}

pub(crate) fn parse_properties(
    v: Option<&Value>,
) -> Result<BTreeMap<String, PropertyValue>, TiledParseError> {
    let mut map = BTreeMap::new();
    let Some(arr) = v.and_then(|x| x.as_array()) else {
        return Ok(map);
    };
    for prop in arr {
        let name = prop
            .get("name")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let ptype = prop
            .get("type")
            .and_then(|x| x.as_str())
            .unwrap_or("string");
        let pval = prop.get("value");
        let value = parse_property_value(ptype, pval)?;
        map.insert(name, value);
    }
    Ok(map)
}
