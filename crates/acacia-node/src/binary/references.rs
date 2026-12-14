#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use alloc::format;
use alloc::string::ToString;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use alloc::vec::Vec;

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use crate::error::NodeError;
use crate::file::{MAX_SERIALIZED_REFERENCE_ID, SerializedReferenceEntry, SerializedReferenceTable};

use super::read_fault::ReadFault;
use super::read_fault::ReferenceFault;
use super::read_fault::ReferenceSite;

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub(super) fn encode_reference_table(table: &SerializedReferenceTable) -> Result<Vec<u8>, NodeError> {
    let entry_count = u32::try_from(table.len())
        .map_err(|_| NodeError::BinarySer("serialized reference table has too many entries".to_string()))?;
    if entry_count == 0 {
        return Err(NodeError::BinarySer(
            "empty serialized reference tables must be omitted".to_string(),
        ));
    }

    let mut data = Vec::new();
    data.extend_from_slice(&entry_count.to_le_bytes());
    for (rid, entry) in table.entries() {
        if rid == 0 || rid > MAX_SERIALIZED_REFERENCE_ID {
            return Err(NodeError::BinarySer(format!(
                "serialized reference RID {rid} is outside 1..={MAX_SERIALIZED_REFERENCE_ID}"
            )));
        }
        if entry.type_id() == 0 {
            return Err(NodeError::BinarySer(format!(
                "serialized reference RID {rid} has type ID zero"
            )));
        }
        let fixed_len = u32::try_from(entry.fixed().len())
            .map_err(|_| NodeError::BinarySer(format!("serialized reference RID {rid} fixed payload exceeds 4 GiB")))?;
        let dynamic_count = u32::try_from(entry.dynamic().len())
            .map_err(|_| NodeError::BinarySer(format!("serialized reference RID {rid} has too many dynamic fields")))?;
        data.extend_from_slice(&rid.to_le_bytes());
        data.extend_from_slice(&entry.type_id().to_le_bytes());
        data.extend_from_slice(&fixed_len.to_le_bytes());
        data.extend_from_slice(&dynamic_count.to_le_bytes());
        data.extend_from_slice(entry.fixed());
        for (name, bytes) in entry.dynamic() {
            if name.is_empty() {
                return Err(NodeError::BinarySer(format!(
                    "serialized reference RID {rid} has an empty dynamic field name"
                )));
            }
            let name_len = u32::try_from(name.len()).map_err(|_| {
                NodeError::BinarySer(format!(
                    "serialized reference RID {rid} dynamic field name exceeds 4 GiB"
                ))
            })?;
            let data_len = u32::try_from(bytes.len()).map_err(|_| {
                NodeError::BinarySer(format!(
                    "serialized reference RID {rid} dynamic field {name:?} exceeds 4 GiB"
                ))
            })?;
            data.extend_from_slice(&name_len.to_le_bytes());
            data.extend_from_slice(&data_len.to_le_bytes());
            data.extend_from_slice(name.as_bytes());
            data.extend_from_slice(bytes);
        }
    }
    Ok(data)
}

pub(super) fn decode_reference_table<'a>(data: &'a [u8]) -> Result<SerializedReferenceTable, ReadFault<'a>> {
    let mut cursor = ReferenceCursor::new(data);
    let count = cursor.read_u32(ReferenceSite::EntryCount)?;
    if count == 0 {
        return Err(ReadFault::Reference {
            node: None,
            fault: ReferenceFault::ZeroEntries,
        });
    }
    let mut table = SerializedReferenceTable::new();
    let mut previous_rid = None;
    for _ in 0..count {
        let rid_position = cursor.position();
        let rid = cursor.read_u64(ReferenceSite::Rid)?;
        if rid == 0 || rid > MAX_SERIALIZED_REFERENCE_ID {
            return Err(ReadFault::Reference {
                node: None,
                fault: ReferenceFault::RidOutOfRange { at: rid_position, rid },
            });
        }
        if previous_rid.is_some_and(|previous| rid <= previous) {
            return Err(ReadFault::Reference {
                node: None,
                fault: ReferenceFault::RidsNotSorted { at: rid_position },
            });
        }
        previous_rid = Some(rid);

        let type_position = cursor.position();
        let type_id = cursor.read_u64(ReferenceSite::TypeId { rid })?;
        if type_id == 0 {
            return Err(ReadFault::Reference {
                node: None,
                fault: ReferenceFault::TypeIdZero { at: type_position, rid },
            });
        }
        let fixed_len_position = cursor.position();
        let fixed_len = usize::try_from(cursor.read_u32(ReferenceSite::FixedPayloadLength { rid })?).map_err(|_| {
            ReadFault::Reference {
                node: None,
                fault: ReferenceFault::NotAddressable {
                    at: fixed_len_position,
                    site: ReferenceSite::FixedPayloadLength { rid },
                },
            }
        })?;
        let dynamic_count = cursor.read_u32(ReferenceSite::DynamicFieldCount { rid })?;
        let fixed = cursor
            .read_bytes(fixed_len, ReferenceSite::FixedPayload { rid })?
            .to_vec();
        let mut dynamic = alloc::collections::BTreeMap::new();
        let mut previous_name: Option<&str> = None;
        for field_index in 0..dynamic_count {
            let field_position = cursor.position();
            let name_len = usize::try_from(cursor.read_u32(ReferenceSite::FieldNameLength {
                rid,
                field: field_index,
            })?)
            .map_err(|_| ReadFault::Reference {
                node: None,
                fault: ReferenceFault::NotAddressable {
                    at: field_position,
                    site: ReferenceSite::FieldNameLength {
                        rid,
                        field: field_index,
                    },
                },
            })?;
            let data_len_position = cursor.position();
            let data_len = usize::try_from(cursor.read_u32(ReferenceSite::FieldDataLength {
                rid,
                field: field_index,
            })?)
            .map_err(|_| ReadFault::Reference {
                node: None,
                fault: ReferenceFault::NotAddressable {
                    at: data_len_position,
                    site: ReferenceSite::FieldDataLength {
                        rid,
                        field: field_index,
                    },
                },
            })?;
            let name_bytes = cursor.read_bytes(
                name_len,
                ReferenceSite::FieldName {
                    rid,
                    field: field_index,
                },
            )?;
            let name = core::str::from_utf8(name_bytes).map_err(|error| ReadFault::Reference {
                node: None,
                fault: ReferenceFault::NameNotUtf8 {
                    at: field_position,
                    rid,
                    field: field_index,
                    error,
                },
            })?;
            if name.is_empty() {
                return Err(ReadFault::Reference {
                    node: None,
                    fault: ReferenceFault::EmptyName {
                        at: field_position,
                        rid,
                    },
                });
            }
            if previous_name.is_some_and(|previous| name <= previous) {
                return Err(ReadFault::Reference {
                    node: None,
                    fault: ReferenceFault::NamesNotSorted {
                        at: field_position,
                        rid,
                    },
                });
            }
            let bytes = cursor
                .read_bytes(
                    data_len,
                    ReferenceSite::FieldPayload {
                        rid,
                        field: field_index,
                        name,
                    },
                )?
                .to_vec();
            previous_name = Some(name);
            dynamic.insert(name.to_string(), bytes);
        }
        let entry = SerializedReferenceEntry::new(type_id, fixed, dynamic).map_err(|error| ReadFault::Reference {
            node: None,
            fault: ReferenceFault::Validation {
                at: rid_position,
                rid,
                error,
            },
        })?;
        table.insert(rid, entry).map_err(|error| ReadFault::Reference {
            node: None,
            fault: ReferenceFault::Validation {
                at: rid_position,
                rid,
                error,
            },
        })?;
    }
    if !cursor.at_end() {
        return Err(ReadFault::Reference {
            node: None,
            fault: ReferenceFault::TrailingBytes { at: cursor.position() },
        });
    }
    Ok(table)
}

struct ReferenceCursor<'a> {
    data: &'a [u8],
    position: usize,
}

impl<'a> ReferenceCursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, position: 0 }
    }

    fn position(&self) -> usize {
        self.position
    }

    fn at_end(&self) -> bool {
        self.position == self.data.len()
    }

    fn read_u32(&mut self, site: ReferenceSite<'a>) -> Result<u32, ReadFault<'a>> {
        Ok(u32::from_le_bytes(self.read_bytes(4, site)?.try_into().unwrap()))
    }

    fn read_u64(&mut self, site: ReferenceSite<'a>) -> Result<u64, ReadFault<'a>> {
        Ok(u64::from_le_bytes(self.read_bytes(8, site)?.try_into().unwrap()))
    }

    fn read_bytes(&mut self, len: usize, site: ReferenceSite<'a>) -> Result<&'a [u8], ReadFault<'a>> {
        let start = self.position;
        let end = start.checked_add(len).ok_or(ReadFault::Reference {
            node: None,
            fault: ReferenceFault::RangeOverflow { at: start, site },
        })?;
        let bytes = self.data.get(start..end).ok_or_else(|| ReadFault::Reference {
            node: None,
            fault: ReferenceFault::Truncated {
                at: start,
                site,
                need: len,
                have: self.data.len().saturating_sub(start),
            },
        })?;
        self.position = end;
        Ok(bytes)
    }
}
