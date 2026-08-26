fn read_binary_header(data: &[u8]) -> Result<BinaryHeader, ReadFault<'_>> {
    if data.len() < HEADER_SIZE {
        return Err(ReadFault::Static("file too small for header"));
    }
    let mut cursor = LayoutCursor::new(&data[..HEADER_SIZE], 0);
    let header = BinaryHeader {
        magic: cursor.read_array("header magic")?,
        version: cursor.read_u32("header version")?,
        node_count: cursor.read_u32("node count")?,
        component_blob_count: cursor.read_u32("component blob count")?,
        entry_count: cursor.read_u32("entry count")?,
        node_header_entry: cursor.read_u32("node header entry")?,
        reference_data_offset: cursor.read_u64("reference data offset")?,
        entry_table_offset: cursor.read_u64("entry table offset")?,
    };
    cursor.finish("header")?;
    Ok(header)
}

fn read_node_record(data: &[u8], offset: usize) -> Result<BinaryNodeRecord, ReadFault<'_>> {
    let end = offset
        .checked_add(NODE_RECORD_SIZE)
        .ok_or(ReadFault::Static("node record end overflows"))?;
    let bytes = data
        .get(offset..end)
        .ok_or(ReadFault::NodeRecordExceedsTable { offset })?;
    let mut cursor = LayoutCursor::new(bytes, offset);
    let record = BinaryNodeRecord {
        uuid: cursor.read_array("node UUID")?,
        parent_uuid: cursor.read_array("parent UUID")?,
        name_entry: cursor.read_u32("name entry")?,
        component_start: cursor.read_u32("component start")?,
        component_count: cursor.read_u32("component count")?,
        order: cursor.read_i32("node order")?,
        transform_entry: cursor.read_u32("transform entry")?,
        scripts_entry: cursor.read_u32("scripts entry")?,
        instance_entry: cursor.read_u32("instance entry")?,
        overrides_entry: cursor.read_u32("overrides entry")?,
        dimension_entry: cursor.read_u32("dimension entry")?,
        refs_offset: cursor.read_u32("references offset")?,
        refs_len: cursor.read_u32("references length")?,
        transform_kind: cursor.read_u8("transform kind")?,
        _pad: cursor.read_array("node record padding")?,
    };
    if record._pad != [0; 3] {
        return Err(ReadFault::NodeRecordNonzeroPadding { offset });
    }
    cursor.finish("node record")?;
    Ok(record)
}

fn read_component_blobs(
    data: &[u8],
    offset: usize,
    count: usize,
) -> Result<Vec<BinaryComponentBlob>, ReadFault<'_>> {
    let table_len = count
        .checked_mul(COMPONENT_BLOB_SIZE)
        .ok_or(ReadFault::Static("component table size overflows"))?;
    let end = offset
        .checked_add(table_len)
        .ok_or(ReadFault::Static("component table end overflows"))?;
    let bytes = data
        .get(offset..end)
        .ok_or(ReadFault::ComponentTableExceedsData {
            end,
            len: data.len(),
        })?;
    let mut cursor = LayoutCursor::new(bytes, offset);
    let mut blobs = Vec::with_capacity(count);
    for _ in 0..count {
        blobs.push(BinaryComponentBlob {
            type_name_entry: cursor.read_u32("component type entry")?,
            data_entry: cursor.read_u32("component data entry")?,
        });
    }
    cursor.finish("component table")?;
    Ok(blobs)
}

struct LayoutCursor<'a> {
    bytes: &'a [u8],
    base_offset: usize,
    position: usize,
}

impl<'a> LayoutCursor<'a> {
    fn new(bytes: &'a [u8], base_offset: usize) -> Self {
        Self {
            bytes,
            base_offset,
            position: 0,
        }
    }

    fn read_array<const N: usize>(
        &mut self,
        label: &'static str,
    ) -> Result<[u8; N], ReadFault<'a>> {
        self.read_bytes(N, label)?
            .try_into()
            .map_err(|_| ReadFault::ExpectedBytes { expected: N, label })
    }

    fn read_u8(&mut self, label: &'static str) -> Result<u8, ReadFault<'a>> {
        Ok(self.read_bytes(1, label)?[0])
    }

    fn read_u32(&mut self, label: &'static str) -> Result<u32, ReadFault<'a>> {
        Ok(u32::from_le_bytes(self.read_array(label)?))
    }

    fn read_i32(&mut self, label: &'static str) -> Result<i32, ReadFault<'a>> {
        Ok(i32::from_le_bytes(self.read_array(label)?))
    }

    fn read_u64(&mut self, label: &'static str) -> Result<u64, ReadFault<'a>> {
        Ok(u64::from_le_bytes(self.read_array(label)?))
    }

    fn read_bytes(
        &mut self,
        len: usize,
        label: &'static str,
    ) -> Result<&'a [u8], ReadFault<'a>> {
        let absolute = self
            .base_offset
            .checked_add(self.position)
            .ok_or(ReadFault::BytePositionOverflow { label })?;
        let end = self
            .position
            .checked_add(len)
            .ok_or(ReadFault::LabelRangeOverflow { label })?;
        let bytes = self
            .bytes
            .get(self.position..end)
            .ok_or(ReadFault::TruncatedLabel {
                at: absolute,
                label,
            })?;
        self.position = end;
        Ok(bytes)
    }

    fn finish(&self, label: &'static str) -> Result<(), ReadFault<'a>> {
        if self.position != self.bytes.len() {
            return Err(ReadFault::UnreadBytes {
                label,
                count: self.bytes.len() - self.position,
            });
        }
        Ok(())
    }
}
