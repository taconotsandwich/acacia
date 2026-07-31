use std::collections::BTreeMap;

const SAVE_MAGIC: &[u8; 4] = b"ACSV";
pub(in crate::scenario) const REVIEWED_FORMAT: u32 = 1;
pub(in crate::scenario) const REVIEWED_SCHEMA: u32 = 1;

#[derive(Clone, Debug, PartialEq)]
pub(in crate::scenario) struct InspectedSave {
    pub format: u32,
    pub schema: u32,
    pub timestamp_unix_seconds: i64,
    pub metadata: BTreeMap<String, String>,
    pub fields: BTreeMap<String, InspectedValue>,
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::scenario) enum InspectedValue {
    Bool(bool),
    Int32(i32),
    Int64(i64),
    Float32Bits(u32),
    Float64Bits(u64),
    String(String),
    Enum(String),
    Array(Vec<Self>),
    Object(BTreeMap<String, Self>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::scenario) enum InspectionError {
    UnexpectedEnd {
        offset: usize,
        requested: usize,
        remaining: usize,
    },
    WrongMagic([u8; 4]),
    InvalidUtf8 {
        context: &'static str,
    },
    InvalidBool(u8),
    InvalidPayloadLength {
        field_type: u8,
        expected: usize,
        actual: usize,
    },
    UnknownFieldType(u8),
    DuplicateMetadata(String),
    DuplicateField(String),
    TrailingBytes {
        context: &'static str,
        count: usize,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::scenario) enum ReviewedSaveError {
    Malformed(InspectionError),
    UnsupportedFormat { expected: u32, actual: u32 },
    UnsupportedSchema { expected: u32, actual: u32 },
}

pub(in crate::scenario) fn inspect_save(bytes: &[u8]) -> Result<InspectedSave, InspectionError> {
    let mut cursor = Cursor::new(bytes);
    let magic = cursor.array::<4>()?;
    if &magic != SAVE_MAGIC {
        return Err(InspectionError::WrongMagic(magic));
    }
    let format = cursor.u32()?;
    let schema = cursor.u32()?;
    let timestamp_unix_seconds = cursor.i64()?;
    let metadata_count = cursor.u32()?;
    let mut metadata = BTreeMap::new();
    for _ in 0..metadata_count {
        let key = cursor.length_prefixed_string("metadata key")?;
        let value = cursor.length_prefixed_string("metadata value")?;
        if metadata.insert(key.clone(), value).is_some() {
            return Err(InspectionError::DuplicateMetadata(key));
        }
    }
    let field_payload_length = cursor.u32()? as usize;
    let mut field_cursor = Cursor::new(cursor.bytes(field_payload_length)?);
    let fields = inspect_fields(&mut field_cursor)?;
    field_cursor.finish("field payload")?;
    cursor.finish("save container")?;
    Ok(InspectedSave {
        format,
        schema,
        timestamp_unix_seconds,
        metadata,
        fields,
    })
}

pub(in crate::scenario) fn inspect_reviewed_save(
    bytes: &[u8],
) -> Result<InspectedSave, ReviewedSaveError> {
    let inspected = inspect_save(bytes).map_err(ReviewedSaveError::Malformed)?;
    if inspected.format != REVIEWED_FORMAT {
        return Err(ReviewedSaveError::UnsupportedFormat {
            expected: REVIEWED_FORMAT,
            actual: inspected.format,
        });
    }
    if inspected.schema != REVIEWED_SCHEMA {
        return Err(ReviewedSaveError::UnsupportedSchema {
            expected: REVIEWED_SCHEMA,
            actual: inspected.schema,
        });
    }
    Ok(inspected)
}

fn inspect_fields(
    cursor: &mut Cursor<'_>,
) -> Result<BTreeMap<String, InspectedValue>, InspectionError> {
    let field_count = cursor.u32()?;
    let mut fields = BTreeMap::new();
    for _ in 0..field_count {
        let name_length = cursor.u16()? as usize;
        let name = cursor.string(name_length, "field name")?;
        let field_type = cursor.u8()?;
        let payload_length = cursor.u32()? as usize;
        let value = inspect_value(field_type, cursor.bytes(payload_length)?)?;
        if fields.insert(name.clone(), value).is_some() {
            return Err(InspectionError::DuplicateField(name));
        }
    }
    Ok(fields)
}

fn inspect_value(field_type: u8, payload: &[u8]) -> Result<InspectedValue, InspectionError> {
    match field_type {
        0 => {
            require_payload_length(field_type, payload, 1)?;
            match payload[0] {
                0 => Ok(InspectedValue::Bool(false)),
                1 => Ok(InspectedValue::Bool(true)),
                value => Err(InspectionError::InvalidBool(value)),
            }
        }
        1 => {
            require_payload_length(field_type, payload, 4)?;
            Ok(InspectedValue::Int32(i32::from_le_bytes(
                payload.try_into().expect("length was checked"),
            )))
        }
        2 => {
            require_payload_length(field_type, payload, 8)?;
            Ok(InspectedValue::Int64(i64::from_le_bytes(
                payload.try_into().expect("length was checked"),
            )))
        }
        3 => {
            require_payload_length(field_type, payload, 4)?;
            Ok(InspectedValue::Float32Bits(u32::from_le_bytes(
                payload.try_into().expect("length was checked"),
            )))
        }
        4 => {
            require_payload_length(field_type, payload, 8)?;
            Ok(InspectedValue::Float64Bits(u64::from_le_bytes(
                payload.try_into().expect("length was checked"),
            )))
        }
        5 => decode_payload_string(payload, "string payload").map(InspectedValue::String),
        6 => decode_payload_string(payload, "enum payload").map(InspectedValue::Enum),
        7 => {
            let mut cursor = Cursor::new(payload);
            let item_count = cursor.u32()?;
            let mut values = Vec::with_capacity(item_count as usize);
            for _ in 0..item_count {
                let item_type = cursor.u8()?;
                let item_length = cursor.u32()? as usize;
                values.push(inspect_value(item_type, cursor.bytes(item_length)?)?);
            }
            cursor.finish("array payload")?;
            Ok(InspectedValue::Array(values))
        }
        8 => {
            let mut cursor = Cursor::new(payload);
            let fields = inspect_fields(&mut cursor)?;
            cursor.finish("object payload")?;
            Ok(InspectedValue::Object(fields))
        }
        other => Err(InspectionError::UnknownFieldType(other)),
    }
}

fn require_payload_length(
    field_type: u8,
    payload: &[u8],
    expected: usize,
) -> Result<(), InspectionError> {
    if payload.len() == expected {
        Ok(())
    } else {
        Err(InspectionError::InvalidPayloadLength {
            field_type,
            expected,
            actual: payload.len(),
        })
    }
}

fn decode_payload_string(payload: &[u8], context: &'static str) -> Result<String, InspectionError> {
    std::str::from_utf8(payload)
        .map(str::to_owned)
        .map_err(|_| InspectionError::InvalidUtf8 { context })
}

struct Cursor<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Cursor<'a> {
    const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn bytes(&mut self, length: usize) -> Result<&'a [u8], InspectionError> {
        let remaining = self.bytes.len().saturating_sub(self.offset);
        if remaining < length {
            return Err(InspectionError::UnexpectedEnd {
                offset: self.offset,
                requested: length,
                remaining,
            });
        }
        let start = self.offset;
        self.offset += length;
        Ok(&self.bytes[start..self.offset])
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], InspectionError> {
        Ok(self
            .bytes(N)?
            .try_into()
            .expect("requested slice length matches array"))
    }

    fn u8(&mut self) -> Result<u8, InspectionError> {
        Ok(self.bytes(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, InspectionError> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    fn u32(&mut self) -> Result<u32, InspectionError> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    fn i64(&mut self) -> Result<i64, InspectionError> {
        Ok(i64::from_le_bytes(self.array()?))
    }

    fn string(&mut self, length: usize, context: &'static str) -> Result<String, InspectionError> {
        decode_payload_string(self.bytes(length)?, context)
    }

    fn length_prefixed_string(&mut self, context: &'static str) -> Result<String, InspectionError> {
        let length = self.u32()? as usize;
        self.string(length, context)
    }

    fn finish(self, context: &'static str) -> Result<(), InspectionError> {
        let remaining = self.bytes.len().saturating_sub(self.offset);
        if remaining == 0 {
            Ok(())
        } else {
            Err(InspectionError::TrailingBytes {
                context,
                count: remaining,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approved_save_bytes() -> Vec<u8> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/persistence_state/artifacts/approved-save.hex");
        let encoded = std::fs::read_to_string(path).unwrap();
        crate::scenario::reviewed_persistence::decode_hex(&encoded).unwrap()
    }

    #[test]
    fn independent_inspector_rejects_trailing_bytes() {
        let mut bytes = approved_save_bytes();
        bytes.push(0);

        assert!(matches!(
            inspect_reviewed_save(&bytes),
            Err(ReviewedSaveError::Malformed(
                InspectionError::TrailingBytes {
                    context: "save container",
                    count: 1,
                }
            ))
        ));
    }

    #[test]
    fn independent_inspector_distinguishes_valid_unsupported_schema() {
        let mut bytes = approved_save_bytes();
        bytes[8..12].copy_from_slice(&(REVIEWED_SCHEMA + 1).to_le_bytes());
        let inspected = inspect_save(&bytes).unwrap();

        assert_eq!(inspected.schema, REVIEWED_SCHEMA + 1);
        assert_eq!(
            inspect_reviewed_save(&bytes),
            Err(ReviewedSaveError::UnsupportedSchema {
                expected: REVIEWED_SCHEMA,
                actual: REVIEWED_SCHEMA + 1,
            })
        );
    }
}
