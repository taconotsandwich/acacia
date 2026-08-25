#[cfg(any(feature = "authoring", all(test, feature = "std")))]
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

fn decode_reference_table(data: &[u8]) -> Result<SerializedReferenceTable, String> {
    let mut cursor = ReferenceCursor::new(data);
    let count = cursor.read_u32("reference entry count")?;
    if count == 0 {
        return Err("byte 0: encoded reference table has zero entries".to_string());
    }
    let mut table = SerializedReferenceTable::new();
    let mut previous_rid = None;
    for _ in 0..count {
        let rid_position = cursor.position();
        let rid = cursor.read_u64("reference RID")?;
        if rid == 0 || rid > MAX_SERIALIZED_REFERENCE_ID {
            return Err(format!(
                "byte {rid_position}: serialized reference RID {rid} is outside 1..={MAX_SERIALIZED_REFERENCE_ID}"
            ));
        }
        if previous_rid.is_some_and(|previous| rid <= previous) {
            return Err(format!(
                "byte {rid_position}: serialized reference RIDs are duplicate or not strictly sorted"
            ));
        }
        previous_rid = Some(rid);

        let type_position = cursor.position();
        let type_id = cursor.read_u64(&format!("reference RID {rid} type ID"))?;
        if type_id == 0 {
            return Err(format!(
                "byte {type_position}: serialized reference RID {rid} has type ID zero"
            ));
        }
        let fixed_len_position = cursor.position();
        let fixed_len = usize::try_from(
            cursor.read_u32(&format!("reference RID {rid} fixed payload length"))?,
        )
        .map_err(|_| {
            format!(
                "byte {fixed_len_position}: reference RID {rid} fixed payload length is not addressable"
            )
        })?;
        let dynamic_count =
            cursor.read_u32(&format!("reference RID {rid} dynamic field count"))?;
        let fixed = cursor
            .read_bytes(fixed_len, &format!("reference RID {rid} fixed payload"))?
            .to_vec();
        let mut dynamic = alloc::collections::BTreeMap::new();
        let mut previous_name: Option<String> = None;
        for field_index in 0..dynamic_count {
            let field_position = cursor.position();
            let field_site = format!("reference RID {rid} dynamic field {field_index}");
            let name_len = usize::try_from(
                cursor.read_u32(&format!("{field_site} name length"))?,
            )
            .map_err(|_| format!("byte {field_position}: {field_site} name length is not addressable"))?;
            let data_len_position = cursor.position();
            let data_len = usize::try_from(
                cursor.read_u32(&format!("{field_site} data length"))?,
            )
            .map_err(|_| {
                format!("byte {data_len_position}: {field_site} data length is not addressable")
            })?;
            let name_bytes = cursor.read_bytes(name_len, &format!("{field_site} name"))?;
            let name = core::str::from_utf8(name_bytes)
                .map_err(|error| {
                    format!(
                        "byte {field_position}: reference RID {rid} dynamic field {field_index} name is not UTF-8: {error}"
                    )
                })?
                .to_string();
            if name.is_empty() {
                return Err(format!(
                    "byte {field_position}: serialized reference RID {rid} has an empty dynamic field name"
                ));
            }
            if previous_name
                .as_ref()
                .is_some_and(|previous| name.as_str() <= previous.as_str())
            {
                return Err(format!(
                    "byte {field_position}: serialized reference RID {rid} dynamic field names are duplicate or not strictly sorted"
                ));
            }
            previous_name = Some(name.clone());
            let bytes = cursor
                .read_bytes(data_len, &format!("{field_site} {name:?} payload"))?
                .to_vec();
            dynamic.insert(name, bytes);
        }
        let entry = SerializedReferenceEntry::new(type_id, fixed, dynamic)
            .map_err(|error| format!("byte {rid_position}: reference RID {rid}: {error}"))?;
        table
            .insert(rid, entry)
            .map_err(|error| format!("byte {rid_position}: reference RID {rid}: {error}"))?;
    }
    if !cursor.at_end() {
        return Err(format!(
            "byte {}: serialized reference table contains trailing bytes",
            cursor.position()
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

    fn position(&self) -> usize {
        self.position
    }

    fn at_end(&self) -> bool {
        self.position == self.data.len()
    }

    fn read_u32(&mut self, label: &str) -> Result<u32, String> {
        Ok(u32::from_le_bytes(
            self.read_bytes(4, label)?.try_into().unwrap(),
        ))
    }

    fn read_u64(&mut self, label: &str) -> Result<u64, String> {
        Ok(u64::from_le_bytes(
            self.read_bytes(8, label)?.try_into().unwrap(),
        ))
    }

    fn read_bytes(&mut self, len: usize, label: &str) -> Result<&'a [u8], String> {
        let start = self.position;
        let end = start
            .checked_add(len)
            .ok_or_else(|| format!("byte {start}: {label} range overflows"))?;
        let bytes = self.data.get(start..end).ok_or_else(|| {
            format!(
                "byte {start}: truncated {label}; need {len} byte(s), have {}",
                self.data.len().saturating_sub(start)
            )
        })?;
        self.position = end;
        Ok(bytes)
    }
}
