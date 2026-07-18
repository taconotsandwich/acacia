fn encode_reference_table(table: &SerializedReferenceTable) -> Result<Vec<u8>, NodeError> {
    let entry_count = u32::try_from(table.len()).map_err(|_| {
        NodeError::BinarySer("serialized reference table has too many entries".to_string())
    })?;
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
        let fixed_len = u32::try_from(entry.fixed().len()).map_err(|_| {
            NodeError::BinarySer(format!(
                "serialized reference RID {rid} fixed payload exceeds 4 GiB"
            ))
        })?;
        let dynamic_count = u32::try_from(entry.dynamic().len()).map_err(|_| {
            NodeError::BinarySer(format!(
                "serialized reference RID {rid} has too many dynamic fields"
            ))
        })?;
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

/// Serialize a node's `scripts` table to the v1 self-describing container.
///
/// Managed (C#) entries ride as one TOML sub-table (untouched); native (Rust)
/// entries ride as `(name, TLV bytes)` pairs, so the packed file carries no TOML
/// text for a native script's fields. The layout is:
///
/// ```text
/// [u8 container_version = 1]
/// [u32 managed_toml_len][managed_toml_bytes]
/// [u32 native_count]
/// native* := [u32 name_len][name_utf8][u32 tlv_len][tlv_bytes]
/// ```

fn decode_reference_table(data: &[u8]) -> Result<SerializedReferenceTable, NodeError> {
    let mut cursor = ReferenceCursor::new(data);
    let count = cursor.read_u32()?;
    if count == 0 {
        return Err(NodeError::BinaryDe(
            "encoded reference table has zero entries".to_string(),
        ));
    }
    let mut table = SerializedReferenceTable::new();
    let mut previous_rid = None;
    for _ in 0..count {
        let rid = cursor.read_u64()?;
        if rid == 0 || rid > MAX_SERIALIZED_REFERENCE_ID {
            return Err(NodeError::BinaryDe(format!(
                "serialized reference RID {rid} is outside 1..={MAX_SERIALIZED_REFERENCE_ID}"
            )));
        }
        if previous_rid.is_some_and(|previous| rid <= previous) {
            return Err(NodeError::BinaryDe(
                "serialized reference RIDs are duplicate or not strictly sorted".to_string(),
            ));
        }
        previous_rid = Some(rid);

        let type_id = cursor.read_u64()?;
        if type_id == 0 {
            return Err(NodeError::BinaryDe(format!(
                "serialized reference RID {rid} has type ID zero"
            )));
        }
        let fixed_len = cursor.read_u32()? as usize;
        let dynamic_count = cursor.read_u32()?;
        let fixed = cursor.read_bytes(fixed_len)?.to_vec();
        let mut dynamic = std::collections::BTreeMap::new();
        let mut previous_name: Option<String> = None;
        for _ in 0..dynamic_count {
            let name_len = cursor.read_u32()? as usize;
            let data_len = cursor.read_u32()? as usize;
            let name_bytes = cursor.read_bytes(name_len)?;
            let name = std::str::from_utf8(name_bytes)
                .map_err(|error| NodeError::BinaryDe(error.to_string()))?
                .to_string();
            if name.is_empty() {
                return Err(NodeError::BinaryDe(format!(
                    "serialized reference RID {rid} has an empty dynamic field name"
                )));
            }
            if previous_name
                .as_ref()
                .is_some_and(|previous| name.as_str() <= previous.as_str())
            {
                return Err(NodeError::BinaryDe(format!(
                    "serialized reference RID {rid} dynamic field names are duplicate or not strictly sorted"
                )));
            }
            previous_name = Some(name.clone());
            dynamic.insert(name, cursor.read_bytes(data_len)?.to_vec());
        }
        let entry =
            SerializedReferenceEntry::new(type_id, fixed, dynamic).map_err(NodeError::BinaryDe)?;
        table.insert(rid, entry).map_err(NodeError::BinaryDe)?;
    }
    if !cursor.at_end() {
        return Err(NodeError::BinaryDe(
            "serialized reference table contains trailing bytes".to_string(),
        ));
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

    fn at_end(&self) -> bool {
        self.position == self.data.len()
    }

    fn read_u8(&mut self) -> Result<u8, NodeError> {
        Ok(self.read_bytes(1)?[0])
    }

    fn read_u32(&mut self) -> Result<u32, NodeError> {
        let bytes: [u8; 4] = self
            .read_bytes(4)?
            .try_into()
            .map_err(|_| NodeError::BinaryDe("expected four bytes".to_string()))?;
        Ok(u32::from_le_bytes(bytes))
    }

    fn read_u64(&mut self) -> Result<u64, NodeError> {
        let bytes: [u8; 8] = self
            .read_bytes(8)?
            .try_into()
            .map_err(|_| NodeError::BinaryDe("expected eight bytes".to_string()))?;
        Ok(u64::from_le_bytes(bytes))
    }

    fn read_bytes(&mut self, len: usize) -> Result<&'a [u8], NodeError> {
        let end = self
            .position
            .checked_add(len)
            .ok_or_else(|| NodeError::BinaryDe("reference payload range overflows".to_string()))?;
        let bytes = self.data.get(self.position..end).ok_or_else(|| {
            NodeError::BinaryDe("truncated serialized reference table".to_string())
        })?;
        self.position = end;
        Ok(bytes)
    }
}
