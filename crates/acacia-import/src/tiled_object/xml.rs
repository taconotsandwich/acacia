use std::collections::BTreeMap;

use quick_xml::events::Event;
use quick_xml::{Reader, XmlVersion};

use super::{ObjectShape, PropertyValue, TiledObject};
use crate::tiled_map::TiledParseError;

pub(crate) fn parse_object_group_objects(
    reader: &mut Reader<&[u8]>,
) -> Result<Vec<TiledObject>, TiledParseError> {
    let mut objects = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) if e.name().as_ref() == b"object" => {
                objects.push(parse_object(reader, e)?);
            }
            Ok(Event::Empty(ref e)) if e.name().as_ref() == b"object" => {
                objects.push(parse_object_empty(e)?);
            }
            Ok(Event::End(ref e)) if e.name().as_ref() == b"objectgroup" => break,
            Ok(Event::Eof) => break,
            Err(err) => return Err(TiledParseError::Xml(err.to_string())),
            _ => {}
        }
    }
    Ok(objects)
}

pub(crate) fn parse_object_empty(
    e: &quick_xml::events::BytesStart<'_>,
) -> Result<TiledObject, TiledParseError> {
    let mut id = None;
    let mut name = String::new();
    let mut class = String::new();
    let mut x = 0.0f64;
    let mut y = 0.0f64;
    let mut width = 0.0f64;
    let mut height = 0.0f64;
    let mut rotation = 0.0f64;
    let mut visible = true;
    let mut gid: Option<u32> = None;

    for attr in e.attributes() {
        let attr = attr?;
        let val = attr
            .normalized_value(XmlVersion::Implicit1_0)
            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
        match attr.key.as_ref() {
            b"id" => id = Some(parse_u32("object.id", &val)?),
            b"name" => name = val.into_owned(),
            b"class" => class = val.into_owned(),
            b"type" => {
                return Err(TiledParseError::InvalidValue {
                    field: "object.type".to_string(),
                    value: val.to_string(),
                })
            }
            b"x" => x = parse_f64("object.x", &val)?,
            b"y" => y = parse_f64("object.y", &val)?,
            b"width" => width = parse_f64("object.width", &val)?,
            b"height" => height = parse_f64("object.height", &val)?,
            b"rotation" => rotation = parse_f64("object.rotation", &val)?,
            b"visible" => visible = parse_xml_bool("object.visible", &val)?,
            b"gid" => gid = Some(parse_u32("object.gid", &val)?),
            _ => {}
        }
    }
    let id = id.ok_or_else(|| TiledParseError::MissingField("object.id".to_string()))?;

    let shape = if let Some(g) = gid {
        ObjectShape::Tile { gid: g }
    } else {
        ObjectShape::Rectangle
    };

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
        properties: BTreeMap::new(),
    })
}

pub(crate) fn parse_object(
    reader: &mut Reader<&[u8]>,
    start: &quick_xml::events::BytesStart<'_>,
) -> Result<TiledObject, TiledParseError> {
    let mut id = None;
    let mut name = String::new();
    let mut class = String::new();
    let mut x = 0.0f64;
    let mut y = 0.0f64;
    let mut width = 0.0f64;
    let mut height = 0.0f64;
    let mut rotation = 0.0f64;
    let mut visible = true;
    let mut gid: Option<u32> = None;

    for attr in start.attributes() {
        let attr = attr?;
        let val = attr
            .normalized_value(XmlVersion::Implicit1_0)
            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
        match attr.key.as_ref() {
            b"id" => id = Some(parse_u32("object.id", &val)?),
            b"name" => name = val.into_owned(),
            b"class" => class = val.into_owned(),
            b"type" => {
                return Err(TiledParseError::InvalidValue {
                    field: "object.type".to_string(),
                    value: val.to_string(),
                })
            }
            b"x" => x = parse_f64("object.x", &val)?,
            b"y" => y = parse_f64("object.y", &val)?,
            b"width" => width = parse_f64("object.width", &val)?,
            b"height" => height = parse_f64("object.height", &val)?,
            b"rotation" => rotation = parse_f64("object.rotation", &val)?,
            b"visible" => visible = parse_xml_bool("object.visible", &val)?,
            b"gid" => gid = Some(parse_u32("object.gid", &val)?),
            _ => {}
        }
    }
    let id = id.ok_or_else(|| TiledParseError::MissingField("object.id".to_string()))?;

    // Detect shape from children
    let mut shape_override: Option<ObjectShape> = gid.map(|gid| ObjectShape::Tile { gid });
    let mut properties: BTreeMap<String, PropertyValue> = BTreeMap::new();

    loop {
        match reader.read_event() {
            Ok(Event::Empty(ref e)) => match e.name().as_ref() {
                b"ellipse" => {
                    if shape_override.is_none() {
                        shape_override = Some(ObjectShape::Ellipse);
                    }
                }
                b"point" => {
                    if shape_override.is_none() {
                        shape_override = Some(ObjectShape::Point);
                    }
                }
                b"polygon" => {
                    if shape_override.is_none() {
                        let pts = parse_point_attr(e)?;
                        shape_override = Some(ObjectShape::Polygon { points: pts });
                    }
                }
                b"polyline" => {
                    if shape_override.is_none() {
                        let pts = parse_point_attr(e)?;
                        shape_override = Some(ObjectShape::Polyline { points: pts });
                    }
                }
                _ => {}
            },
            Ok(Event::Start(ref e)) => match e.name().as_ref() {
                b"ellipse" => {
                    if shape_override.is_none() {
                        shape_override = Some(ObjectShape::Ellipse);
                    }
                    skip_element(reader)?;
                }
                b"point" => {
                    if shape_override.is_none() {
                        shape_override = Some(ObjectShape::Point);
                    }
                    skip_element(reader)?;
                }
                b"polygon" => {
                    if shape_override.is_none() {
                        let pts = parse_point_attr(e)?;
                        shape_override = Some(ObjectShape::Polygon { points: pts });
                    }
                    skip_element(reader)?;
                }
                b"polyline" => {
                    if shape_override.is_none() {
                        let pts = parse_point_attr(e)?;
                        shape_override = Some(ObjectShape::Polyline { points: pts });
                    }
                    skip_element(reader)?;
                }
                b"properties" => {
                    properties = parse_properties(reader)?;
                }
                _ => skip_element(reader)?,
            },
            Ok(Event::End(ref e)) if e.name().as_ref() == b"object" => break,
            Ok(Event::Eof) => break,
            Err(err) => return Err(TiledParseError::Xml(err.to_string())),
            _ => {}
        }
    }

    let shape = shape_override.unwrap_or(ObjectShape::Rectangle);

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

/// Parse `points="x1,y1 x2,y2 ..."` attribute into a vec of `[f64; 2]`.
fn parse_point_attr(
    e: &quick_xml::events::BytesStart<'_>,
) -> Result<Vec<[f64; 2]>, TiledParseError> {
    for attr in e.attributes() {
        let attr = attr?;
        if attr.key.as_ref() == b"points" {
            let val = attr
                .normalized_value(XmlVersion::Implicit1_0)
                .map_err(|e| TiledParseError::Xml(e.to_string()))?;
            return parse_points_str(&val);
        }
    }
    Err(TiledParseError::MissingField("polygon.points".to_string()))
}

fn parse_points_str(s: &str) -> Result<Vec<[f64; 2]>, TiledParseError> {
    let mut pts = Vec::new();
    for pair in s.split_whitespace() {
        let mut it = pair.splitn(2, ',');
        let px = it
            .next()
            .ok_or_else(|| TiledParseError::MissingField("point.x".to_string()))?
            .parse()
            .map_err(|_| TiledParseError::InvalidValue {
                field: "point.x".to_string(),
                value: pair.to_string(),
            })?;
        let py = it
            .next()
            .ok_or_else(|| TiledParseError::MissingField("point.y".to_string()))?
            .parse()
            .map_err(|_| TiledParseError::InvalidValue {
                field: "point.y".to_string(),
                value: pair.to_string(),
            })?;
        pts.push([px, py]);
    }
    Ok(pts)
}

pub(crate) fn parse_properties(
    reader: &mut Reader<&[u8]>,
) -> Result<BTreeMap<String, PropertyValue>, TiledParseError> {
    let mut map = BTreeMap::new();
    loop {
        match reader.read_event() {
            Ok(Event::Empty(ref e)) if e.name().as_ref() == b"property" => {
                let (k, v) = parse_property_attrs(e)?;
                map.insert(k, v);
            }
            Ok(Event::Start(ref e)) if e.name().as_ref() == b"property" => {
                // Multiline string value
                let (k, mut v) = parse_property_attrs(e)?;
                if let PropertyValue::String(_) = &v {
                    let content = read_text_content(reader, b"property")?;
                    v = PropertyValue::String(content.trim().to_string());
                } else {
                    skip_element(reader)?;
                }
                map.insert(k, v);
            }
            Ok(Event::End(ref e)) if e.name().as_ref() == b"properties" => break,
            Ok(Event::Eof) => break,
            Err(err) => return Err(TiledParseError::Xml(err.to_string())),
            _ => {}
        }
    }
    Ok(map)
}

fn parse_property_attrs(
    e: &quick_xml::events::BytesStart<'_>,
) -> Result<(String, PropertyValue), TiledParseError> {
    let mut name = None;
    let mut ptype = "string".to_string();
    let mut value_str = String::new();

    for attr in e.attributes() {
        let attr = attr?;
        let val = attr
            .normalized_value(XmlVersion::Implicit1_0)
            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
        match attr.key.as_ref() {
            b"name" => name = Some(val.into_owned()),
            b"type" => ptype = val.into_owned(),
            b"value" => value_str = val.into_owned(),
            _ => {}
        }
    }

    let pval =
        match ptype.as_str() {
            "string" => PropertyValue::String(value_str),
            "int" => PropertyValue::Int(value_str.parse().map_err(|_| {
                TiledParseError::InvalidValue {
                    field: "property int".to_string(),
                    value: value_str.clone(),
                }
            })?),
            "float" => PropertyValue::Float(value_str.parse().map_err(|_| {
                TiledParseError::InvalidValue {
                    field: "property float".to_string(),
                    value: value_str.clone(),
                }
            })?),
            "bool" => PropertyValue::Bool(parse_xml_bool("property bool", &value_str)?),
            "file" => PropertyValue::File(value_str),
            "color" => PropertyValue::Color(value_str),
            "object" => PropertyValue::Object(value_str.parse().map_err(|_| {
                TiledParseError::InvalidValue {
                    field: "property object".to_string(),
                    value: value_str.clone(),
                }
            })?),
            other => {
                return Err(TiledParseError::InvalidValue {
                    field: "property.type".to_string(),
                    value: other.to_string(),
                })
            }
        };

    let name = name.ok_or_else(|| TiledParseError::MissingField("property.name".to_string()))?;
    Ok((name, pval))
}

fn parse_u32(field: &str, value: &str) -> Result<u32, TiledParseError> {
    value.parse().map_err(|_| TiledParseError::InvalidValue {
        field: field.to_string(),
        value: value.to_string(),
    })
}

fn parse_f64(field: &str, value: &str) -> Result<f64, TiledParseError> {
    value.parse().map_err(|_| TiledParseError::InvalidValue {
        field: field.to_string(),
        value: value.to_string(),
    })
}

fn parse_xml_bool(field: &str, value: &str) -> Result<bool, TiledParseError> {
    match value {
        "0" | "false" => Ok(false),
        "1" | "true" => Ok(true),
        _ => Err(TiledParseError::InvalidValue {
            field: field.to_string(),
            value: value.to_string(),
        }),
    }
}

/// Read all text content until the closing `end_tag`, consuming any nested
/// elements (not expected in data/text nodes).
pub(crate) fn read_text_content(
    reader: &mut Reader<&[u8]>,
    end_tag: &[u8],
) -> Result<String, TiledParseError> {
    let mut buf = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Text(e)) => {
                let text = e
                    .decode()
                    .map_err(|e| TiledParseError::Xml(e.to_string()))?;
                buf.push_str(&text);
            }
            Ok(Event::CData(e)) => {
                let text = e
                    .decode()
                    .map_err(|e| TiledParseError::Xml(e.to_string()))?;
                buf.push_str(&text);
            }
            Ok(Event::End(ref e)) if e.name().as_ref() == end_tag => break,
            Ok(Event::Eof) => break,
            Err(err) => return Err(TiledParseError::Xml(err.to_string())),
            _ => {}
        }
    }
    Ok(buf)
}

/// Skip all events until the matching closing tag for the currently-open
/// element. Call after reading a `Start` event you want to discard.
pub(crate) fn skip_element(reader: &mut Reader<&[u8]>) -> Result<(), TiledParseError> {
    let mut depth = 1usize;
    loop {
        match reader.read_event() {
            Ok(Event::Start(_)) => depth += 1,
            Ok(Event::End(_)) => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            Ok(Event::Eof) => break,
            Err(err) => return Err(TiledParseError::Xml(err.to_string())),
            _ => {}
        }
    }
    Ok(())
}
