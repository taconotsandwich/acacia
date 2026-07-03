use std::convert::TryFrom;

use super::PersistenceError;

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
            0 => Ok(FieldType::Bool),
            1 => Ok(FieldType::Int32),
            2 => Ok(FieldType::Int64),
            3 => Ok(FieldType::Float32),
            4 => Ok(FieldType::Float64),
            5 => Ok(FieldType::String),
            6 => Ok(FieldType::Enum),
            7 => Ok(FieldType::Array),
            8 => Ok(FieldType::Object),
            other => Err(PersistenceError::InvalidData(format!(
                "unknown field type tag {other}"
            ))),
        }
    }
}

pub fn decode_fields(input: &[u8]) -> Result<toml::value::Table, PersistenceError> {
    let mut reader = Reader::new(input);
    let table = decode_fields_from_reader(&mut reader)?;
    reader.expect_end()?;
    Ok(table)
}

pub fn encode_fields(table: &toml::value::Table) -> Result<Vec<u8>, PersistenceError> {
    let mut out = Vec::new();
    let mut entries = table.iter().collect::<Vec<_>>();
    entries.sort_by_key(|(key, _)| key.as_str());
    write_u32(&mut out, entries.len() as u32);
    for (name, value) in entries {
        let name_bytes = name.as_bytes();
        if name_bytes.len() > u16::MAX as usize {
            return Err(PersistenceError::InvalidData(format!(
                "field name '{name}' is too long"
            )));
        }
        let (field_type, payload) = encode_value(value)?;
        write_u16(&mut out, name_bytes.len() as u16);
        out.extend_from_slice(name_bytes);
        out.push(field_type as u8);
        write_u32(&mut out, payload.len() as u32);
        out.extend_from_slice(&payload);
    }
    Ok(out)
}

fn decode_fields_from_reader(
    reader: &mut Reader<'_>,
) -> Result<toml::value::Table, PersistenceError> {
    let field_count = reader.read_u32()? as usize;
    let mut table = toml::value::Table::new();
    for _ in 0..field_count {
        let name_len = reader.read_u16()? as usize;
        let name = std::str::from_utf8(reader.read_bytes(name_len)?)
            .map_err(|err| PersistenceError::InvalidData(err.to_string()))?
            .to_string();
        let field_type = FieldType::try_from(reader.read_u8()?)?;
        let payload_len = reader.read_u32()? as usize;
        let payload = reader.read_bytes(payload_len)?;
        let value = decode_value(field_type, payload)?;
        table.insert(name, value);
    }
    Ok(table)
}

fn decode_value(field_type: FieldType, payload: &[u8]) -> Result<toml::Value, PersistenceError> {
    match field_type {
        FieldType::Bool => {
            if payload.len() != 1 {
                return Err(PersistenceError::InvalidData(
                    "bool payload must be 1 byte".to_string(),
                ));
            }
            Ok(toml::Value::Boolean(payload[0] != 0))
        }
        FieldType::Int32 => {
            let bytes = fixed_bytes::<4>(payload, "int32")?;
            Ok(toml::Value::Integer(i32::from_le_bytes(bytes) as i64))
        }
        FieldType::Int64 => {
            let bytes = fixed_bytes::<8>(payload, "int64")?;
            Ok(toml::Value::Integer(i64::from_le_bytes(bytes)))
        }
        FieldType::Float32 => {
            let bytes = fixed_bytes::<4>(payload, "float32")?;
            Ok(toml::Value::Float(f32::from_le_bytes(bytes) as f64))
        }
        FieldType::Float64 => {
            let bytes = fixed_bytes::<8>(payload, "float64")?;
            Ok(toml::Value::Float(f64::from_le_bytes(bytes)))
        }
        FieldType::String | FieldType::Enum => Ok(toml::Value::String(
            std::str::from_utf8(payload)
                .map_err(|err| PersistenceError::InvalidData(err.to_string()))?
                .to_string(),
        )),
        FieldType::Array => decode_array(payload),
        FieldType::Object => {
            let mut reader = Reader::new(payload);
            let table = decode_fields_from_reader(&mut reader)?;
            reader.expect_end()?;
            Ok(toml::Value::Table(table))
        }
    }
}

fn encode_value(value: &toml::Value) -> Result<(FieldType, Vec<u8>), PersistenceError> {
    match value {
        toml::Value::String(value) => Ok((FieldType::String, value.as_bytes().to_vec())),
        toml::Value::Integer(value) => Ok((FieldType::Int64, value.to_le_bytes().to_vec())),
        toml::Value::Float(value) => Ok((FieldType::Float64, value.to_le_bytes().to_vec())),
        toml::Value::Boolean(value) => Ok((FieldType::Bool, vec![u8::from(*value)])),
        toml::Value::Datetime(value) => Ok((FieldType::String, value.to_string().into_bytes())),
        toml::Value::Array(values) => {
            let mut out = Vec::new();
            write_u32(&mut out, values.len() as u32);
            for value in values {
                let (field_type, payload) = encode_value(value)?;
                out.push(field_type as u8);
                write_u32(&mut out, payload.len() as u32);
                out.extend_from_slice(&payload);
            }
            Ok((FieldType::Array, out))
        }
        toml::Value::Table(table) => Ok((FieldType::Object, encode_fields(table)?)),
    }
}

fn decode_array(payload: &[u8]) -> Result<toml::Value, PersistenceError> {
    let mut reader = Reader::new(payload);
    let count = reader.read_u32()? as usize;
    let mut values = Vec::with_capacity(count);
    for _ in 0..count {
        let field_type = FieldType::try_from(reader.read_u8()?)?;
        let payload_len = reader.read_u32()? as usize;
        let payload = reader.read_bytes(payload_len)?;
        values.push(decode_value(field_type, payload)?);
    }
    reader.expect_end()?;
    Ok(toml::Value::Array(values))
}

fn fixed_bytes<const N: usize>(payload: &[u8], label: &str) -> Result<[u8; N], PersistenceError> {
    payload
        .try_into()
        .map_err(|_| PersistenceError::InvalidData(format!("{label} payload must be {N} bytes")))
}

fn write_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn write_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

struct Reader<'a> {
    input: &'a [u8],
    offset: usize,
}

impl<'a> Reader<'a> {
    fn new(input: &'a [u8]) -> Self {
        Self { input, offset: 0 }
    }

    fn read_u8(&mut self) -> Result<u8, PersistenceError> {
        let bytes = self.read_bytes(1)?;
        Ok(bytes[0])
    }

    fn read_u16(&mut self) -> Result<u16, PersistenceError> {
        let bytes = self.read_bytes(2)?;
        Ok(u16::from_le_bytes(bytes.try_into().unwrap()))
    }

    fn read_u32(&mut self) -> Result<u32, PersistenceError> {
        let bytes = self.read_bytes(4)?;
        Ok(u32::from_le_bytes(bytes.try_into().unwrap()))
    }

    fn read_bytes(&mut self, len: usize) -> Result<&'a [u8], PersistenceError> {
        let end = self
            .offset
            .checked_add(len)
            .ok_or_else(|| PersistenceError::InvalidData("buffer offset overflow".to_string()))?;
        if end > self.input.len() {
            return Err(PersistenceError::InvalidData(
                "field buffer ended unexpectedly".to_string(),
            ));
        }
        let bytes = &self.input[self.offset..end];
        self.offset = end;
        Ok(bytes)
    }

    fn expect_end(&self) -> Result<(), PersistenceError> {
        if self.offset == self.input.len() {
            Ok(())
        } else {
            Err(PersistenceError::InvalidData(
                "field buffer has trailing bytes".to_string(),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_buffer_round_trips_nested_values() {
        let mut stats = toml::value::Table::new();
        stats.insert("health".to_string(), toml::Value::Integer(100));
        stats.insert("xp".to_string(), toml::Value::Float(42.5));

        let mut table = toml::value::Table::new();
        table.insert(
            "current_level".to_string(),
            toml::Value::String("forest".to_string()),
        );
        table.insert("hard_mode".to_string(), toml::Value::Boolean(true));
        table.insert(
            "unlocked".to_string(),
            toml::Value::Array(vec![toml::Value::Integer(1), toml::Value::Integer(2)]),
        );
        table.insert("stats".to_string(), toml::Value::Table(stats));

        let encoded = encode_fields(&table).unwrap();
        let decoded = decode_fields(&encoded).unwrap();

        assert_eq!(decoded, table);
    }

    #[test]
    fn narrow_integer_canonicalizes_to_int64_on_readback() {
        // A managed-format buffer carrying one Int32 field (type tag 1, 4-byte payload).
        let mut managed = Vec::new();
        write_u32(&mut managed, 1);
        let name = b"seed";
        write_u16(&mut managed, name.len() as u16);
        managed.extend_from_slice(name);
        managed.push(FieldType::Int32 as u8);
        write_u32(&mut managed, 4);
        managed.extend_from_slice(&1337i32.to_le_bytes());

        // Decoding yields a plain TOML integer (TOML has no Int32), and re-encoding for the
        // read-back path tags it Int64 -- the storage canonicalization the managed decoder must
        // tolerate (it narrows Int64 back to Int32). See PersistenceCodec.DecodeInt32.
        let table = decode_fields(&managed).unwrap();
        assert_eq!(table.get("seed"), Some(&toml::Value::Integer(1337)));

        let reencoded = encode_fields(&table).unwrap();
        let name_len = u16::from_le_bytes([reencoded[4], reencoded[5]]) as usize;
        let type_tag = reencoded[6 + name_len];
        assert_eq!(type_tag, FieldType::Int64 as u8);
    }

    #[test]
    fn field_buffer_rejects_trailing_bytes() {
        let mut encoded = encode_fields(&toml::value::Table::new()).unwrap();
        encoded.push(1);

        let err = decode_fields(&encoded).unwrap_err();

        assert!(matches!(err, PersistenceError::InvalidData(_)));
    }
}
