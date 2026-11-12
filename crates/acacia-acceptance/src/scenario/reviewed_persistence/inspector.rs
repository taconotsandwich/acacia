use std::collections::BTreeMap;

use acacia_binary::Table;
use acacia_binary::binary_value::decode_table;

const SAVE_MAGIC: &[u8; 4] = b"ACSV";
pub(in crate::scenario) const REVIEWED_FORMAT: u32 = 1;
pub(in crate::scenario) const REVIEWED_SCHEMA: u32 = 1;

#[derive(Clone, Debug, PartialEq)]
pub(in crate::scenario) struct InspectedSave {
    pub format: u32,
    pub schema: u32,
    pub timestamp_unix_seconds: i64,
    pub metadata: BTreeMap<String, String>,
    pub fields: Table,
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
    InvalidPayload(String),
    DuplicateMetadata(String),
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
    let payload_length = cursor.u32()? as usize;
    let fields = decode_table(cursor.bytes(payload_length)?)
        .map_err(|error| InspectionError::InvalidPayload(error.to_string()))?;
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

    fn u32(&mut self) -> Result<u32, InspectionError> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    fn i64(&mut self) -> Result<i64, InspectionError> {
        Ok(i64::from_le_bytes(self.array()?))
    }

    fn length_prefixed_string(&mut self, context: &'static str) -> Result<String, InspectionError> {
        let length = self.u32()? as usize;
        std::str::from_utf8(self.bytes(length)?)
            .map(str::to_owned)
            .map_err(|_| InspectionError::InvalidUtf8 { context })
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
#[path = "../../tests/scenario/reviewed_persistence/inspector/mod.rs"]
mod tests;
