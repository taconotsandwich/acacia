use std::collections::BTreeMap;
use std::convert::TryFrom;

use acacia_binary::binary_io::{
    checked_u32_len, read_bytes, read_str, read_u8, read_u32, write_str, write_u32,
};

use super::{PersistenceError, expect_end, invalid};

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
    let mut pos = 0;
    let field_count = read_u32(input, &mut pos)? as usize;
    let mut fields = PersistenceFields::new();
    for _ in 0..field_count {
        let name = read_str(input, &mut pos)?.to_owned();
        let field_type = FieldType::try_from(read_u8(input, &mut pos)?)?;
        let payload_len = read_u32(input, &mut pos)? as usize;
        let value = decode_value(field_type, read_bytes(input, &mut pos, payload_len)?)?;
        if fields.insert(name.clone(), value).is_some() {
            return Err(invalid(format!("duplicate persistence field '{name}'")));
        }
    }
    expect_end(input, pos)?;
    Ok(fields)
}

pub fn encode_fields(fields: &PersistenceFields) -> Result<Vec<u8>, PersistenceError> {
    let mut output = Vec::new();
    write_u32(&mut output, checked_u32_len(fields.len(), "field count")?);
    for (name, value) in fields {
        write_str(&mut output, name)?;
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
        FieldType::Object => decode_fields(payload).map(PersistenceValue::Object),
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
    let mut pos = 0;
    let count = read_u32(payload, &mut pos)? as usize;
    let mut values = Vec::with_capacity(count);
    for _ in 0..count {
        let field_type = FieldType::try_from(read_u8(payload, &mut pos)?)?;
        let payload_len = read_u32(payload, &mut pos)? as usize;
        values.push(decode_value(
            field_type,
            read_bytes(payload, &mut pos, payload_len)?,
        )?);
    }
    expect_end(payload, pos)?;
    Ok(PersistenceValue::Array(values))
}

fn fixed_bytes<const N: usize>(payload: &[u8], label: &str) -> Result<[u8; N], PersistenceError> {
    payload
        .try_into()
        .map_err(|_| invalid(format!("{label} payload must be {N} bytes")))
}

#[cfg(test)]
#[path = "tests/field_codec/mod.rs"]
mod tests;
