use std::collections::BTreeMap;

use crate::{AsepriteError, PropertyMap, PropertyValue, UserData};

use super::bytes::ByteReader;

const MAX_PROPERTY_DEPTH: usize = 128;
const MAX_PROPERTY_VALUES: usize = 1_000_000;

pub(super) fn parse_user_data(reader: &mut ByteReader<'_>) -> Result<UserData, AsepriteError> {
    let flags_offset = reader.offset();
    let flags = reader.u32()?;
    if flags & !0x7 != 0 {
        return Err(AsepriteError::unsupported(
            flags_offset,
            format!("user-data flags contain unknown bits {:#x}", flags & !0x7),
        ));
    }
    let text = (flags & 1 != 0).then(|| reader.string()).transpose()?;
    let color = (flags & 2 != 0)
        .then(|| -> Result<[u8; 4], AsepriteError> {
            Ok([reader.u8()?, reader.u8()?, reader.u8()?, reader.u8()?])
        })
        .transpose()?;
    let property_maps = if flags & 4 != 0 {
        parse_property_maps(reader)?
    } else {
        BTreeMap::new()
    };
    Ok(UserData {
        text,
        color,
        property_maps,
    })
}

fn parse_property_maps(
    reader: &mut ByteReader<'_>,
) -> Result<BTreeMap<u32, PropertyMap>, AsepriteError> {
    let size_offset = reader.offset();
    let size = usize::try_from(reader.u32()?).map_err(|_| AsepriteError::Limit {
        message: "property-map block size does not fit usize".to_string(),
    })?;
    if size < 8 {
        return Err(AsepriteError::invalid(
            size_offset,
            format!("property-map block size {size} is smaller than 8"),
        ));
    }
    let mut block = reader.subreader(size - 4)?;
    let map_count = checked_count(block.u32()?, "property maps")?;
    let mut maps = BTreeMap::new();
    for _ in 0..map_count {
        let key_offset = block.offset();
        let key = block.u32()?;
        let map = parse_property_map(&mut block, 0)?;
        if maps.insert(key, map).is_some() {
            return Err(AsepriteError::invalid(
                key_offset,
                format!("duplicate property-map key {key}"),
            ));
        }
    }
    block.finish("property-map block")?;
    Ok(maps)
}

fn parse_property_map(
    reader: &mut ByteReader<'_>,
    depth: usize,
) -> Result<PropertyMap, AsepriteError> {
    ensure_depth(depth)?;
    let count = checked_count(reader.u32()?, "properties")?;
    let mut map = BTreeMap::new();
    for _ in 0..count {
        let name_offset = reader.offset();
        let name = reader.string()?;
        if name.is_empty() {
            return Err(AsepriteError::invalid(
                name_offset,
                "property name must not be empty",
            ));
        }
        let value_type = reader.u16()?;
        let value = parse_property_value(reader, value_type, depth + 1)?;
        if map.insert(name.clone(), value).is_some() {
            return Err(AsepriteError::invalid(
                name_offset,
                format!("duplicate property name '{name}'"),
            ));
        }
    }
    Ok(map)
}

fn parse_property_value(
    reader: &mut ByteReader<'_>,
    value_type: u16,
    depth: usize,
) -> Result<PropertyValue, AsepriteError> {
    ensure_depth(depth)?;
    Ok(match value_type {
        0x0001 => {
            let offset = reader.offset();
            let value = match reader.u8()? {
                0 => false,
                1 => true,
                value => {
                    return Err(AsepriteError::invalid(
                        offset,
                        format!("boolean property value must be 0 or 1, got {value}"),
                    ));
                }
            };
            PropertyValue::Bool(value)
        }
        0x0002 => PropertyValue::I8(reader.i8()?),
        0x0003 => PropertyValue::U8(reader.u8()?),
        0x0004 => PropertyValue::I16(reader.i16()?),
        0x0005 => PropertyValue::U16(reader.u16()?),
        0x0006 => PropertyValue::I32(reader.i32()?),
        0x0007 => PropertyValue::U32(reader.u32()?),
        0x0008 => PropertyValue::I64(reader.i64()?),
        0x0009 => PropertyValue::U64(reader.u64()?),
        0x000a => PropertyValue::Fixed(reader.i32()?),
        0x000b => PropertyValue::F32(reader.f32()?),
        0x000c => PropertyValue::F64(reader.f64()?),
        0x000d => PropertyValue::String(reader.string()?),
        0x000e => PropertyValue::Point([reader.i32()?, reader.i32()?]),
        0x000f => PropertyValue::Size([reader.i32()?, reader.i32()?]),
        0x0010 => PropertyValue::Rect([reader.i32()?, reader.i32()?, reader.i32()?, reader.i32()?]),
        0x0011 => parse_vector(reader, depth)?,
        0x0012 => PropertyValue::Map(parse_property_map(reader, depth)?),
        0x0013 => PropertyValue::Uuid(reader.uuid()?),
        other => {
            return Err(AsepriteError::unsupported(
                reader.offset().saturating_sub(2),
                format!("property type {other:#06x}"),
            ));
        }
    })
}

fn parse_vector(reader: &mut ByteReader<'_>, depth: usize) -> Result<PropertyValue, AsepriteError> {
    let count = checked_count(reader.u32()?, "property vector elements")?;
    let homogeneous_type = reader.u16()?;
    let mut values = Vec::with_capacity(count);
    for _ in 0..count {
        let element_type = if homogeneous_type == 0 {
            reader.u16()?
        } else {
            homogeneous_type
        };
        values.push(parse_property_value(reader, element_type, depth + 1)?);
    }
    Ok(PropertyValue::Vector(values))
}

fn ensure_depth(depth: usize) -> Result<(), AsepriteError> {
    if depth > MAX_PROPERTY_DEPTH {
        return Err(AsepriteError::Limit {
            message: format!("property nesting exceeds {MAX_PROPERTY_DEPTH} levels"),
        });
    }
    Ok(())
}

fn checked_count(value: u32, label: &str) -> Result<usize, AsepriteError> {
    let count = usize::try_from(value).map_err(|_| AsepriteError::Limit {
        message: format!("{label} count does not fit usize"),
    })?;
    if count > MAX_PROPERTY_VALUES {
        return Err(AsepriteError::Limit {
            message: format!("{label} count {count} exceeds {MAX_PROPERTY_VALUES}"),
        });
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boolean_property_rejects_noncanonical_encoding() {
        let mut reader = ByteReader::new(&[2]);
        let error = parse_property_value(&mut reader, 0x0001, 0).unwrap_err();
        assert!(matches!(
            error,
            AsepriteError::Invalid {
                offset: 0,
                message
            } if message == "boolean property value must be 0 or 1, got 2"
        ));
    }
}
