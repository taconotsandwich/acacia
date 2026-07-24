/// Serialize a `NodeFile` to the archetype-aligned binary format.
///
/// Layout:
/// 1. Fixed-size header (magic, version, counts, offsets)
/// 2. Node table: fixed-stride records
/// 3. Component blob descriptors
/// 4. Node header (binary_value-encoded)
/// 5. Concatenated per-node serialized-reference-table blobs
/// 6. String table: concatenated null-terminated strings
pub fn write_binary(tree: &NodeFile) -> Result<Vec<u8>, NodeError> {
    // The both-present conflict can only arise when both dimension slices are
    // built; without them a node carries at most one transform field.
    #[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
    for node in &tree.nodes {
        if node.transform_2d.is_some() && node.transform_3d.is_some() {
            return Err(NodeError::BinarySer(format!(
                "node {} has both 2D and 3D transform data",
                node.id
            )));
        }
    }
    crate::load::validate_node_file(tree)?;

    let mut string_table = StringTableBuilder::new();

    // Pre-compute all string table entries.
    let mut node_records = Vec::with_capacity(tree.nodes.len());
    let mut component_blobs = Vec::new();
    let mut reference_data = Vec::new();

    for node in &tree.nodes {
        let name_entry = string_table.add(&node.name);

        // The transform payload kind records only which transform table (if any)
        // is present: 2D, 3D, or none. It is independent of the node's dimension,
        // which is stored explicitly below; a transformless dimensional node
        // (e.g. a `dimension = "3d"` root with no transform) writes an empty
        // payload here yet keeps its authored dimension.
        // A node carries at most one transform table (enforced above when both
        // dimension slices are built). Encode whichever is present; a general or
        // transformless node keeps the empty (len 0) sentinel and does not encode.
        #[allow(unused_mut)]
        let mut transform_kind = TRANSFORM_KIND_NONE;
        #[allow(unused_mut)]
        let mut transform_bytes: Vec<u8> = Vec::new();
        #[cfg(feature = "dimension-2d")]
        if let Some(transform_2d) = &node.transform_2d {
            transform_kind = TRANSFORM_KIND_2D;
            transform_bytes = binary_value::encode(
                &acacia_binary::to_value(transform_2d)
                    .map_err(|e| NodeError::BinarySer(e.to_string()))?,
            );
        }
        #[cfg(feature = "dimension-3d")]
        if let Some(transform_3d) = &node.transform_3d {
            transform_kind = TRANSFORM_KIND_3D;
            transform_bytes = binary_value::encode(
                &acacia_binary::to_value(transform_3d)
                    .map_err(|e| NodeError::BinarySer(e.to_string()))?,
            );
        }
        let transform_entry = string_table.add_bytes(&transform_bytes);

        // Authored dimension marker. Node validation above rejects missing
        // or unknown markers before they can enter the packed representation.
        let dimension_entry = match &node.dimension {
            Some(dimension) => string_table.add(dimension),
            None => StringEntry { offset: 0, len: 0 },
        };

        // Every script kind shares one binary-value table representation.
        let scripts_entry = if node.scripts.is_empty() {
            StringEntry { offset: 0, len: 0 }
        } else {
            let blob = write_scripts_blob(&node.scripts)?;
            string_table.add_bytes(&blob)
        };

        // Instance path.
        let instance_entry = match &node.instance {
            Some(path) => string_table.add(path),
            None => StringEntry { offset: 0, len: 0 },
        };

        // Overrides.
        let overrides_entry = match &node.overrides {
            Some(table) => {
                let encoded = binary_value::encode(&acacia_binary::Value::Table(table.clone()));
                string_table.add_bytes(&encoded)
            }
            None => StringEntry { offset: 0, len: 0 },
        };

        let component_start = component_blobs.len() as u32;
        for (comp_name, comp_value) in &node.components {
            let type_name_entry = string_table.add(comp_name);
            let comp_encoded = binary_value::encode(comp_value);
            let data_entry = string_table.add_bytes(&comp_encoded);
            component_blobs.push(BinaryComponentBlob {
                type_name_offset: type_name_entry.offset as u32,
                type_name_len: type_name_entry.len as u32,
                data_offset: data_entry.offset as u32,
                data_len: data_entry.len as u32,
            });
        }
        let component_count = component_blobs.len() as u32 - component_start;

        let (refs_offset, refs_len) = if node.refs.is_empty() {
            (0, 0)
        } else {
            let encoded = encode_reference_table(&node.refs)?;
            let offset = u32::try_from(reference_data.len()).map_err(|_| {
                NodeError::BinarySer("reference-data section exceeds 4 GiB".to_string())
            })?;
            let len = u32::try_from(encoded.len()).map_err(|_| {
                NodeError::BinarySer("serialized reference table exceeds 4 GiB".to_string())
            })?;
            reference_data.extend_from_slice(&encoded);
            (offset, len)
        };

        let parent_bytes = match node.parent {
            Some(p) => *p.as_bytes(),
            None => [0u8; 16],
        };

        node_records.push(BinaryNodeRecord {
            uuid: *node.id.as_bytes(),
            parent_uuid: parent_bytes,
            name_offset: name_entry.offset as u32,
            name_len: name_entry.len as u32,
            component_start,
            component_count,
            order: node.order,
            transform_offset: transform_entry.offset as u32,
            transform_len: transform_entry.len as u32,
            scripts_offset: scripts_entry.offset as u32,
            scripts_len: scripts_entry.len as u32,
            instance_offset: instance_entry.offset as u32,
            instance_len: instance_entry.len as u32,
            overrides_offset: overrides_entry.offset as u32,
            overrides_len: overrides_entry.len as u32,
            dimension_offset: dimension_entry.offset as u32,
            dimension_len: dimension_entry.len as u32,
            refs_offset,
            refs_len,
            transform_kind,
            _pad: [0u8; 3],
        });
    }

    // Serialize node header via the binary_value codec.
    let node_header_bytes = binary_value::encode(
        &acacia_binary::to_value(&tree.header).map_err(|e| NodeError::BinarySer(e.to_string()))?,
    );

    // Calculate offsets.
    let node_table_offset = HEADER_SIZE;
    let component_table_offset = node_table_offset + node_records.len() * NODE_RECORD_SIZE;
    let node_header_data_offset =
        component_table_offset + component_blobs.len() * COMPONENT_BLOB_SIZE;
    let reference_data_offset = node_header_data_offset + node_header_bytes.len();
    let string_table_offset = reference_data_offset + reference_data.len();

    let total_size = string_table_offset + string_table.data.len();
    let mut buf = Vec::with_capacity(total_size);

    // 1. Write header.
    let header = BinaryHeader {
        magic: MAGIC,
        version: BINARY_FORMAT,
        node_count: node_records.len() as u32,
        component_blob_count: component_blobs.len() as u32,
        string_table_offset: string_table_offset as u64,
        node_header_offset: node_header_data_offset as u64,
        reference_data_offset: reference_data_offset as u64,
    };
    buf.extend_from_slice(&header.magic);
    buf.extend_from_slice(&header.version.to_le_bytes());
    buf.extend_from_slice(&header.node_count.to_le_bytes());
    buf.extend_from_slice(&header.component_blob_count.to_le_bytes());
    buf.extend_from_slice(&header.string_table_offset.to_le_bytes());
    buf.extend_from_slice(&header.node_header_offset.to_le_bytes());
    buf.extend_from_slice(&header.reference_data_offset.to_le_bytes());

    // 2. Write node records.
    for rec in &node_records {
        buf.extend_from_slice(&rec.uuid);
        buf.extend_from_slice(&rec.parent_uuid);
        buf.extend_from_slice(&rec.name_offset.to_le_bytes());
        buf.extend_from_slice(&rec.name_len.to_le_bytes());
        buf.extend_from_slice(&rec.component_start.to_le_bytes());
        buf.extend_from_slice(&rec.component_count.to_le_bytes());
        buf.extend_from_slice(&rec.order.to_le_bytes());
        buf.extend_from_slice(&rec.transform_offset.to_le_bytes());
        buf.extend_from_slice(&rec.transform_len.to_le_bytes());
        buf.extend_from_slice(&rec.scripts_offset.to_le_bytes());
        buf.extend_from_slice(&rec.scripts_len.to_le_bytes());
        buf.extend_from_slice(&rec.instance_offset.to_le_bytes());
        buf.extend_from_slice(&rec.instance_len.to_le_bytes());
        buf.extend_from_slice(&rec.overrides_offset.to_le_bytes());
        buf.extend_from_slice(&rec.overrides_len.to_le_bytes());
        buf.extend_from_slice(&rec.dimension_offset.to_le_bytes());
        buf.extend_from_slice(&rec.dimension_len.to_le_bytes());
        buf.extend_from_slice(&rec.refs_offset.to_le_bytes());
        buf.extend_from_slice(&rec.refs_len.to_le_bytes());
        buf.push(rec.transform_kind);
        buf.extend_from_slice(&rec._pad);
    }

    // 3. Write component blob descriptors.
    for blob in &component_blobs {
        buf.extend_from_slice(&blob.type_name_offset.to_le_bytes());
        buf.extend_from_slice(&blob.type_name_len.to_le_bytes());
        buf.extend_from_slice(&blob.data_offset.to_le_bytes());
        buf.extend_from_slice(&blob.data_len.to_le_bytes());
    }

    // 4. Write node header payload.
    buf.extend_from_slice(&node_header_bytes);

    // 5. Write serialized reference tables.
    buf.extend_from_slice(&reference_data);

    // 6. Write string table.
    buf.extend_from_slice(&string_table.data);

    debug_assert_eq!(buf.len(), total_size);

    Ok(buf)
}

/// Helper to build a string table with null-terminated entries.
struct StringTableBuilder {
    data: Vec<u8>,
}

#[derive(Debug, Clone, Copy)]
struct StringEntry {
    offset: usize,
    len: usize,
}

impl StringTableBuilder {
    fn new() -> Self {
        Self { data: Vec::new() }
    }

    fn add(&mut self, s: &str) -> StringEntry {
        self.add_bytes(s.as_bytes())
    }

    /// Append a raw-byte entry with the same null-terminated framing as [`add`].
    /// The stored payload need not be valid UTF-8, so readers must use
    /// `read_bytes` rather than `read`.
    fn add_bytes(&mut self, bytes: &[u8]) -> StringEntry {
        let offset = self.data.len();
        let len = bytes.len();
        self.data.extend_from_slice(bytes);
        self.data.push(0); // null terminator
        StringEntry { offset, len }
    }
}

// ===========================================================================
// Tests
// ===========================================================================
