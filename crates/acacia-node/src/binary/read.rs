pub fn read_binary(data: &[u8]) -> Result<NodeFile, NodeError> {
    if data.len() < 8 {
        return Err(NodeError::BinaryDe("file too small for header".into()));
    }
    if data[0..4] != MAGIC {
        return Err(NodeError::BinaryDe("invalid magic bytes".into()));
    }
    let version = u32::from_le_bytes(data[4..8].try_into().unwrap());
    if version != BINARY_FORMAT {
        return Err(NodeError::BinaryDe(format!(
            "unsupported packed-node format: {version}"
        )));
    }
    read_binary_body(data)
}

fn read_binary_body(data: &[u8]) -> Result<NodeFile, NodeError> {
    if data.len() < HEADER_SIZE {
        return Err(NodeError::BinaryDe("file too small for header".into()));
    }

    let node_count = u32::from_le_bytes(data[8..12].try_into().unwrap()) as usize;
    let component_blob_count = u32::from_le_bytes(data[12..16].try_into().unwrap()) as usize;
    let string_table_offset = read_usize_u64(&data[16..24], "string_table_offset")?;
    let node_header_offset = read_usize_u64(&data[24..32], "node_header_offset")?;
    let reference_data_offset = read_usize_u64(&data[32..40], "reference_data_offset")?;

    let node_table_len = node_count
        .checked_mul(NODE_RECORD_SIZE)
        .ok_or_else(|| NodeError::BinaryDe("node table size overflows".to_string()))?;
    let node_table_end_offset = HEADER_SIZE
        .checked_add(node_table_len)
        .ok_or_else(|| NodeError::BinaryDe("node table end overflows".to_string()))?;
    if node_table_end_offset > data.len() {
        return Err(NodeError::BinaryDe(format!(
            "node table end ({}) exceeds data length ({})",
            node_table_end_offset,
            data.len()
        )));
    }

    let component_table_len = component_blob_count
        .checked_mul(COMPONENT_BLOB_SIZE)
        .ok_or_else(|| NodeError::BinaryDe("component table size overflows".to_string()))?;
    let component_table_end_offset = node_table_end_offset
        .checked_add(component_table_len)
        .ok_or_else(|| NodeError::BinaryDe("component table end overflows".to_string()))?;
    if component_table_end_offset > data.len() {
        return Err(NodeError::BinaryDe(format!(
            "component table end ({}) exceeds data length ({})",
            component_table_end_offset,
            data.len()
        )));
    }

    if node_header_offset != component_table_end_offset {
        return Err(NodeError::BinaryDe(format!(
            "node_header_offset ({node_header_offset}) does not exactly follow component table ({component_table_end_offset})"
        )));
    }
    if reference_data_offset < node_header_offset || string_table_offset < reference_data_offset {
        return Err(NodeError::BinaryDe(
            "packed-node section offsets are not monotonically ordered".to_string(),
        ));
    }
    if node_header_offset < component_table_end_offset
        || node_header_offset > reference_data_offset
        || reference_data_offset > string_table_offset
    {
        return Err(NodeError::BinaryDe(
            "binary section offsets are not monotonically ordered".to_string(),
        ));
    }
    if string_table_offset > data.len() {
        return Err(NodeError::BinaryDe(format!(
            "string_table_offset ({string_table_offset}) exceeds data length ({})",
            data.len()
        )));
    }

    let reference_data = &data[reference_data_offset..string_table_offset];
    let mut reference_coverage = SectionCoverage::new(reference_data.len());
    let string_table = &data[string_table_offset..];
    let mut strings = StringTableReader::new(string_table);

    let node_header_end = reference_data_offset;
    let node_header_bytes = &data[node_header_offset..node_header_end];
    let node_header_value =
        binary_value::decode(node_header_bytes).map_err(|e| NodeError::BinaryDe(e.to_string()))?;
    let node_header: NodeHeader = acacia_binary::from_value(node_header_value)
        .map_err(|error| NodeError::BinaryDe(format!("node header: {error}")))?;

    let mut comp_blobs = Vec::with_capacity(component_blob_count);
    let mut comp_offset = node_table_end_offset;
    for _ in 0..component_blob_count {
        let type_name_offset =
            u32::from_le_bytes(data[comp_offset..comp_offset + 4].try_into().unwrap()) as usize;
        let type_name_len =
            u32::from_le_bytes(data[comp_offset + 4..comp_offset + 8].try_into().unwrap()) as usize;
        let data_offset =
            u32::from_le_bytes(data[comp_offset + 8..comp_offset + 12].try_into().unwrap())
                as usize;
        let data_len =
            u32::from_le_bytes(data[comp_offset + 12..comp_offset + 16].try_into().unwrap())
                as usize;
        comp_blobs.push((type_name_offset, type_name_len, data_offset, data_len));
        comp_offset += COMPONENT_BLOB_SIZE;
    }

    let mut nodes = Vec::with_capacity(node_count);
    let mut offset = HEADER_SIZE;
    let mut expected_component_start = 0usize;
    let mut expected_reference_offset = 0usize;

    for _ in 0..node_count {
        let record_end = offset
            .checked_add(NODE_RECORD_SIZE)
            .ok_or_else(|| NodeError::BinaryDe("node record end overflows".to_string()))?;
        if record_end > node_table_end_offset {
            return Err(NodeError::BinaryDe(
                "node record exceeds the node table".to_string(),
            ));
        }
        let uuid_bytes: [u8; 16] = data[offset..offset + 16].try_into().unwrap();
        let uuid = Uuid::from_bytes(uuid_bytes);
        offset += 16;

        let parent_bytes: [u8; 16] = data[offset..offset + 16].try_into().unwrap();
        let parent = if parent_bytes == [0u8; 16] {
            None
        } else {
            Some(Uuid::from_bytes(parent_bytes))
        };
        offset += 16;

        let name_off = u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap()) as usize;
        let name_len =
            u32::from_le_bytes(data[offset + 4..offset + 8].try_into().unwrap()) as usize;
        offset += 8;

        let comp_start = u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap()) as usize;
        let comp_count =
            u32::from_le_bytes(data[offset + 4..offset + 8].try_into().unwrap()) as usize;
        offset += 8;

        let order = i32::from_le_bytes(data[offset..offset + 4].try_into().unwrap());
        offset += 4;

        let transform_off =
            u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap()) as usize;
        let transform_len =
            u32::from_le_bytes(data[offset + 4..offset + 8].try_into().unwrap()) as usize;
        offset += 8;

        let scripts_off = u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap()) as usize;
        let scripts_len =
            u32::from_le_bytes(data[offset + 4..offset + 8].try_into().unwrap()) as usize;
        offset += 8;

        let instance_off =
            u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap()) as usize;
        let instance_len =
            u32::from_le_bytes(data[offset + 4..offset + 8].try_into().unwrap()) as usize;
        offset += 8;

        let overrides_off =
            u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap()) as usize;
        let overrides_len =
            u32::from_le_bytes(data[offset + 4..offset + 8].try_into().unwrap()) as usize;
        offset += 8;

        let dimension_off =
            u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap()) as usize;
        let dimension_len =
            u32::from_le_bytes(data[offset + 4..offset + 8].try_into().unwrap()) as usize;
        offset += 8;

        let refs_off = u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap()) as usize;
        let refs_len =
            u32::from_le_bytes(data[offset + 4..offset + 8].try_into().unwrap()) as usize;
        offset += 8;

        let transform_kind = data[offset];
        offset += 1;

        if data[offset..offset + 3] != [0, 0, 0] {
            return Err(NodeError::BinaryDe(
                "node record padding is nonzero".to_string(),
            ));
        }
        offset += 3;
        debug_assert_eq!(offset, record_end);

        let name = strings.read(name_off, name_len)?;

        let transform_bytes = strings.read_bytes(transform_off, transform_len)?;
        match transform_kind {
            TRANSFORM_KIND_NONE if !transform_bytes.is_empty() => {
                return Err(NodeError::BinaryDe(
                    "transformless node has a nonempty transform payload".to_string(),
                ));
            }
            TRANSFORM_KIND_2D | TRANSFORM_KIND_3D if transform_bytes.is_empty() => {
                return Err(NodeError::BinaryDe(
                    "typed transform node has an empty transform payload".to_string(),
                ));
            }
            _ => {}
        }
        // `transform_kind` selects which transform table to decode; it does not
        // decide the node's dimension. The authored `dimension` marker is read
        // back verbatim below, so a transformless dimensional node keeps its kind.
        #[cfg(feature = "dimension-3d")]
        let mut transform_3d = None;
        #[cfg(feature = "dimension-2d")]
        let mut transform_2d = None;
        match transform_kind {
            TRANSFORM_KIND_3D => {
                #[cfg(feature = "dimension-3d")]
                {
                    let value = binary_value::decode(transform_bytes)
                        .map_err(|e| NodeError::BinaryDe(e.to_string()))?;
                    let transform: TransformData3D = acacia_binary::from_value(value)
                        .map_err(|error| NodeError::BinaryDe(format!("transform_3d: {error}")))?;
                    transform_3d = Some(transform);
                }
                #[cfg(not(feature = "dimension-3d"))]
                return Err(NodeError::BinaryDe(
                    "packed node requires the dimension-3d engine slice".to_string(),
                ));
            }
            TRANSFORM_KIND_2D => {
                #[cfg(feature = "dimension-2d")]
                {
                    let value = binary_value::decode(transform_bytes)
                        .map_err(|e| NodeError::BinaryDe(e.to_string()))?;
                    let transform: TransformData2D = acacia_binary::from_value(value)
                        .map_err(|error| NodeError::BinaryDe(format!("transform_2d: {error}")))?;
                    transform_2d = Some(transform);
                }
                #[cfg(not(feature = "dimension-2d"))]
                return Err(NodeError::BinaryDe(
                    "packed node requires the dimension-2d engine slice".to_string(),
                ));
            }
            TRANSFORM_KIND_NONE => {}
            other => {
                return Err(NodeError::BinaryDe(format!(
                    "unsupported transform kind: {}",
                    other
                )));
            }
        };

        let dimension = if dimension_len == 0 {
            validate_absent_offset(dimension_off, "dimension")?;
            None
        } else {
            Some(strings.read(dimension_off, dimension_len)?)
        };

        let scripts = if scripts_len == 0 {
            validate_absent_offset(scripts_off, "scripts")?;
            acacia_binary::Table::new()
        } else {
            let bytes = strings.read_bytes(scripts_off, scripts_len)?;
            read_scripts_blob(bytes)?
        };

        let instance = if instance_len == 0 {
            validate_absent_offset(instance_off, "instance")?;
            None
        } else {
            Some(strings.read(instance_off, instance_len)?)
        };

        let overrides = if overrides_len == 0 {
            validate_absent_offset(overrides_off, "overrides")?;
            None
        } else {
            let bytes = strings.read_bytes(overrides_off, overrides_len)?;
            let value =
                binary_value::decode(bytes).map_err(|e| NodeError::BinaryDe(e.to_string()))?;
            match value {
                acacia_binary::Value::Table(table) => Some(table),
                _ => {
                    return Err(NodeError::BinaryDe(
                        "overrides payload is not a table".to_string(),
                    ));
                }
            }
        };

        let comp_end = comp_start
            .checked_add(comp_count)
            .ok_or_else(|| NodeError::BinaryDe("node component range overflows".to_string()))?;
        if comp_start != expected_component_start {
            return Err(NodeError::BinaryDe(format!(
                "node component range starts at {comp_start}, expected {expected_component_start}"
            )));
        }
        if comp_end > comp_blobs.len() {
            return Err(NodeError::BinaryDe(format!(
                "node component range [{}..{}] exceeds component blob count ({})",
                comp_start,
                comp_end,
                comp_blobs.len()
            )));
        }
        expected_component_start = comp_end;

        let mut components = acacia_binary::Table::new();
        for &(tn_off, tn_len, d_off, d_len) in comp_blobs.iter().skip(comp_start).take(comp_count) {
            let type_name = strings.read(tn_off, tn_len)?;
            let comp_bytes = strings.read_bytes(d_off, d_len)?;
            let comp_value =
                binary_value::decode(comp_bytes).map_err(|e| NodeError::BinaryDe(e.to_string()))?;
            if components.insert(type_name.clone(), comp_value).is_some() {
                return Err(NodeError::BinaryDe(format!(
                    "node {uuid} contains duplicate component key {type_name:?}"
                )));
            }
        }

        let refs = if refs_len == 0 {
            validate_absent_offset(refs_off, "refs")?;
            SerializedReferenceTable::new()
        } else {
            if refs_off != expected_reference_offset {
                return Err(NodeError::BinaryDe(format!(
                    "node reference table starts at {refs_off}, expected {expected_reference_offset}"
                )));
            }
            reference_coverage.claim(refs_off, refs_len)?;
            let end = refs_off
                .checked_add(refs_len)
                .ok_or_else(|| NodeError::BinaryDe("reference range overflows".to_string()))?;
            expected_reference_offset = end;
            decode_reference_table(&reference_data[refs_off..end])?
        };

        nodes.push(NodeData {
            id: uuid,
            name,
            order,
            parent,
            dimension,
            #[cfg(feature = "dimension-3d")]
            transform_3d,
            #[cfg(feature = "dimension-2d")]
            transform_2d,
            components,
            scripts,
            refs,
            instance,
            overrides,
        });
    }

    if expected_component_start != comp_blobs.len() {
        return Err(NodeError::BinaryDe(
            "component table contains unreferenced descriptors".to_string(),
        ));
    }
    if expected_reference_offset != reference_data.len() {
        return Err(NodeError::BinaryDe(
            "reference-data section contains unreferenced bytes".to_string(),
        ));
    }
    reference_coverage.finish("reference-data section")?;
    strings.finish()?;

    let node_file = NodeFile {
        header: node_header,
        nodes,
    };
    crate::load::validate_node_file(&node_file)?;
    Ok(node_file)
}

fn read_usize_u64(bytes: &[u8], label: &str) -> Result<usize, NodeError> {
    let value = u64::from_le_bytes(bytes.try_into().unwrap());
    usize::try_from(value)
        .map_err(|_| NodeError::BinaryDe(format!("{label} is not addressable on this platform")))
}

fn validate_absent_offset(offset: usize, label: &str) -> Result<(), NodeError> {
    if offset != 0 {
        return Err(NodeError::BinaryDe(format!(
            "absent {label} payload has nonzero offset {offset}"
        )));
    }
    Ok(())
}

struct SectionCoverage {
    covered: Vec<bool>,
}

impl SectionCoverage {
    fn new(len: usize) -> Self {
        Self {
            covered: vec![false; len],
        }
    }

    fn claim(&mut self, offset: usize, len: usize) -> Result<(), NodeError> {
        let end = offset
            .checked_add(len)
            .ok_or_else(|| NodeError::BinaryDe("section range overflows".to_string()))?;
        let range = self
            .covered
            .get_mut(offset..end)
            .ok_or_else(|| NodeError::BinaryDe("section range is out of bounds".to_string()))?;
        if range.iter().any(|covered| *covered) {
            return Err(NodeError::BinaryDe(
                "section ranges overlap or are referenced more than once".to_string(),
            ));
        }
        range.fill(true);
        Ok(())
    }

    fn finish(&self, label: &str) -> Result<(), NodeError> {
        if self.covered.iter().any(|covered| !*covered) {
            return Err(NodeError::BinaryDe(format!(
                "{label} contains unreferenced or trailing bytes"
            )));
        }
        Ok(())
    }
}

struct StringTableReader<'a> {
    data: &'a [u8],
    coverage: SectionCoverage,
}

impl<'a> StringTableReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            coverage: SectionCoverage::new(data.len()),
        }
    }

    fn read(&mut self, offset: usize, len: usize) -> Result<String, NodeError> {
        let content_end = offset
            .checked_add(len)
            .ok_or_else(|| NodeError::BinaryDe("string table range overflows".to_string()))?;
        let bytes = self.data.get(offset..content_end).ok_or_else(|| {
            NodeError::BinaryDe("string table range is out of bounds".to_string())
        })?;
        let terminated_len = len
            .checked_add(1)
            .ok_or_else(|| NodeError::BinaryDe("string length overflows".to_string()))?;
        let terminator = self.data.get(content_end).ok_or_else(|| {
            NodeError::BinaryDe("string table entry has no null terminator".to_string())
        })?;
        if *terminator != 0 {
            return Err(NodeError::BinaryDe(
                "string table entry has a nonzero terminator".to_string(),
            ));
        }
        self.coverage.claim(offset, terminated_len)?;
        String::from_utf8(bytes.to_vec()).map_err(|error| NodeError::BinaryDe(error.to_string()))
    }

    /// Read a raw-byte entry (no UTF-8 requirement), applying the same
    /// coverage/terminator accounting as [`read`]. Used for binary-value
    /// payloads rather than text.
    fn read_bytes(&mut self, offset: usize, len: usize) -> Result<&'a [u8], NodeError> {
        let data = self.data;
        let content_end = offset
            .checked_add(len)
            .ok_or_else(|| NodeError::BinaryDe("string table range overflows".to_string()))?;
        let bytes = data.get(offset..content_end).ok_or_else(|| {
            NodeError::BinaryDe("string table range is out of bounds".to_string())
        })?;
        let terminated_len = len
            .checked_add(1)
            .ok_or_else(|| NodeError::BinaryDe("string length overflows".to_string()))?;
        let terminator = data.get(content_end).ok_or_else(|| {
            NodeError::BinaryDe("string table entry has no null terminator".to_string())
        })?;
        if *terminator != 0 {
            return Err(NodeError::BinaryDe(
                "string table entry has a nonzero terminator".to_string(),
            ));
        }
        self.coverage.claim(offset, terminated_len)?;
        Ok(bytes)
    }

    fn finish(&self) -> Result<(), NodeError> {
        self.coverage.finish("string table")
    }
}
