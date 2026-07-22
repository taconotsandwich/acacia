use std::collections::BTreeMap;
use std::convert::TryFrom;

use super::binary::{checked_u16_len, checked_u32_len, invalid, write_u16, write_u32, Reader};
use super::PersistenceError;

pub type PersistenceFields = BTreeMap<String, PersistenceValue>;

#[derive(Debug, Clone, PartialEq)]
pub enum PersistenceValue {
    Bool(bool),
    Integer(i64),
    Float(f64),
    String(String),
    Array(Vec<PersistenceValue>),
    Object(PersistenceFields),
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldType {
    Bool = 0,
    Int32 = 1,
    Int64 = 2,
    Float32 = 3,
    Float64 = 4,
    String = 5,
    Enum = 6,
    Array = 7,
    Object = 8,
}

impl TryFrom<u8> for FieldType {
    type Error = PersistenceError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Bool),
            1 => Ok(Self::Int32),
            2 => Ok(Self::Int64),
            3 => Ok(Self::Float32),
            4 => Ok(Self::Float64),
            5 => Ok(Self::String),
            6 => Ok(Self::Enum),
            7 => Ok(Self::Array),
            8 => Ok(Self::Object),
            other => Err(invalid(format!("unknown field type tag {other}"))),
        }
    }
}

pub fn decode_fields(input: &[u8]) -> Result<PersistenceFields, PersistenceError> {
    let mut reader = Reader::new(input);
    let fields = decode_fields_from_reader(&mut reader)?;
    reader.expect_end()?;
    Ok(fields)
}

pub fn encode_fields(fields: &PersistenceFields) -> Result<Vec<u8>, PersistenceError> {
    let mut output = Vec::new();
    write_u32(&mut output, checked_u32_len(fields.len(), "field count")?);
    for (name, value) in fields {
        let name_bytes = name.as_bytes();
        write_u16(
            &mut output,
            checked_u16_len(name_bytes.len(), "field name")?,
        );
        output.extend_from_slice(name_bytes);
        let (field_type, payload) = encode_value(value)?;
        output.push(field_type as u8);
        write_u32(
            &mut output,
            checked_u32_len(payload.len(), "field payload")?,
        );
        output.extend_from_slice(&payload);
    }
    Ok(output)
}

fn decode_fields_from_reader(
    reader: &mut Reader<'_>,
) -> Result<PersistenceFields, PersistenceError> {
    let field_count = reader.read_u32()? as usize;
    let mut fields = PersistenceFields::new();
    for _ in 0..field_count {
        let name_len = reader.read_u16()? as usize;
        let name = std::str::from_utf8(reader.read_bytes(name_len)?)
            .map_err(|error| invalid(format!("field name is not UTF-8: {error}")))?
            .to_owned();
        let field_type = FieldType::try_from(reader.read_u8()?)?;
        let payload_len = reader.read_u32()? as usize;
        let value = decode_value(field_type, reader.read_bytes(payload_len)?)?;
        if fields.insert(name.clone(), value).is_some() {
            return Err(invalid(format!("duplicate persistence field '{name}'")));
        }
    }
    Ok(fields)
}

fn decode_value(
    field_type: FieldType,
    payload: &[u8],
) -> Result<PersistenceValue, PersistenceError> {
    match field_type {
        FieldType::Bool => match payload {
            [0] => Ok(PersistenceValue::Bool(false)),
            [1] => Ok(PersistenceValue::Bool(true)),
            [value] => Err(invalid(format!("bool payload must be 0 or 1, got {value}"))),
            _ => Err(invalid("bool payload must be 1 byte")),
        },
        FieldType::Int32 => Ok(PersistenceValue::Integer(i32::from_le_bytes(fixed_bytes(
            payload, "int32",
        )?) as i64)),
        FieldType::Int64 => Ok(PersistenceValue::Integer(i64::from_le_bytes(fixed_bytes(
            payload, "int64",
        )?))),
        FieldType::Float32 => Ok(PersistenceValue::Float(f32::from_le_bytes(fixed_bytes(
            payload, "float32",
        )?) as f64)),
        FieldType::Float64 => Ok(PersistenceValue::Float(f64::from_le_bytes(fixed_bytes(
            payload, "float64",
        )?))),
        FieldType::String | FieldType::Enum => std::str::from_utf8(payload)
            .map(|value| PersistenceValue::String(value.to_owned()))
            .map_err(|error| invalid(format!("string field is not UTF-8: {error}"))),
        FieldType::Array => decode_array(payload),
        FieldType::Object => {
            let mut reader = Reader::new(payload);
            let fields = decode_fields_from_reader(&mut reader)?;
            reader.expect_end()?;
            Ok(PersistenceValue::Object(fields))
        }
    }
}

fn encode_value(value: &PersistenceValue) -> Result<(FieldType, Vec<u8>), PersistenceError> {
    match value {
        PersistenceValue::Bool(value) => Ok((FieldType::Bool, vec![u8::from(*value)])),
        PersistenceValue::Integer(value) => Ok((FieldType::Int64, value.to_le_bytes().to_vec())),
        PersistenceValue::Float(value) => Ok((FieldType::Float64, value.to_le_bytes().to_vec())),
        PersistenceValue::String(value) => Ok((FieldType::String, value.as_bytes().to_vec())),
        PersistenceValue::Array(values) => {
            let mut output = Vec::new();
            write_u32(
                &mut output,
                checked_u32_len(values.len(), "array item count")?,
            );
            for value in values {
                let (field_type, payload) = encode_value(value)?;
                output.push(field_type as u8);
                write_u32(
                    &mut output,
                    checked_u32_len(payload.len(), "array item payload")?,
                );
                output.extend_from_slice(&payload);
            }
            Ok((FieldType::Array, output))
        }
        PersistenceValue::Object(fields) => Ok((FieldType::Object, encode_fields(fields)?)),
    }
}

fn decode_array(payload: &[u8]) -> Result<PersistenceValue, PersistenceError> {
    let mut reader = Reader::new(payload);
    let count = reader.read_u32()? as usize;
    let mut values = Vec::with_capacity(count);
    for _ in 0..count {
        let field_type = FieldType::try_from(reader.read_u8()?)?;
        let payload_len = reader.read_u32()? as usize;
        values.push(decode_value(field_type, reader.read_bytes(payload_len)?)?);
    }
    reader.expect_end()?;
    Ok(PersistenceValue::Array(values))
}

fn fixed_bytes<const N: usize>(payload: &[u8], label: &str) -> Result<[u8; N], PersistenceError> {
    payload
        .try_into()
        .map_err(|_| invalid(format!("{label} payload must be {N} bytes")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_buffer_round_trips_nested_values() {
        let stats = PersistenceFields::from([
            ("health".to_owned(), PersistenceValue::Integer(100)),
            ("xp".to_owned(), PersistenceValue::Float(42.5)),
        ]);
        let fields = PersistenceFields::from([
            (
                "current_level".to_owned(),
                PersistenceValue::String("forest".to_owned()),
            ),
            ("hard_mode".to_owned(), PersistenceValue::Bool(true)),
            (
                "unlocked".to_owned(),
                PersistenceValue::Array(vec![
                    PersistenceValue::Integer(1),
                    PersistenceValue::Integer(2),
                ]),
            ),
            ("stats".to_owned(), PersistenceValue::Object(stats)),
        ]);

        assert_eq!(
            decode_fields(&encode_fields(&fields).unwrap()).unwrap(),
            fields
        );
    }

    #[test]
    fn narrow_numbers_canonicalize_to_wide_wire_tags() {
        let mut managed = Vec::new();
        write_u32(&mut managed, 1);
        write_u16(&mut managed, 4);
        managed.extend_from_slice(b"seed");
        managed.push(FieldType::Int32 as u8);
        write_u32(&mut managed, 4);
        managed.extend_from_slice(&1337i32.to_le_bytes());

        let fields = decode_fields(&managed).unwrap();
        assert_eq!(fields.get("seed"), Some(&PersistenceValue::Integer(1337)));

        let reencoded = encode_fields(&fields).unwrap();
        assert_eq!(reencoded[10], FieldType::Int64 as u8);
    }

    #[test]
    fn field_buffer_rejects_trailing_bytes() {
        let mut encoded = encode_fields(&PersistenceFields::new()).unwrap();
        encoded.push(1);

        assert!(matches!(
            decode_fields(&encoded),
            Err(PersistenceError::InvalidData(_))
        ));
    }

    #[test]
    fn field_buffer_rejects_noncanonical_bool() {
        let mut encoded = Vec::new();
        write_u32(&mut encoded, 1);
        write_u16(&mut encoded, 1);
        encoded.push(b'b');
        encoded.push(FieldType::Bool as u8);
        write_u32(&mut encoded, 1);
        encoded.push(2);

        assert!(matches!(
            decode_fields(&encoded),
            Err(PersistenceError::InvalidData(_))
        ));
    }
}
