pub fn read_binary(data: &[u8]) -> Result<NodeFile, NodeError> {
    let header = read_binary_header(data)?;
    if header.magic != MAGIC {
        return Err(NodeError::BinaryDe("invalid magic bytes".to_string()));
    }
    if header.version != BINARY_FORMAT {
        return Err(NodeError::BinaryDe(format!(
            "unsupported packed-node format: {}",
            header.version
        )));
    }
    read_binary_body(data, header)
}

fn read_binary_body(data: &[u8], header: BinaryHeader) -> Result<NodeFile, NodeError> {
    let node_count = usize::try_from(header.node_count)
        .map_err(|_| NodeError::BinaryDe("node count is not addressable".to_string()))?;
    let component_blob_count = usize::try_from(header.component_blob_count)
        .map_err(|_| NodeError::BinaryDe("component count is not addressable".to_string()))?;
    let entry_count = usize::try_from(header.entry_count)
        .map_err(|_| NodeError::BinaryDe("entry count is not addressable".to_string()))?;
    let reference_data_offset =
        read_usize_u64(header.reference_data_offset, "reference_data_offset")?;
    let entry_table_offset = read_usize_u64(header.entry_table_offset, "entry_table_offset")?;

    let node_table_len = checked_read_mul(node_count, NODE_RECORD_SIZE, "node table")?;
    let component_table_offset = checked_read_add(HEADER_SIZE, node_table_len, "node table")?;
    let component_table_len = checked_read_mul(
        component_blob_count,
        COMPONENT_BLOB_SIZE,
        "component table",
    )?;
    let expected_reference_data_offset = checked_read_add(
        component_table_offset,
        component_table_len,
        "component table",
    )?;
    if reference_data_offset != expected_reference_data_offset {
        return Err(NodeError::BinaryDe(format!(
            "reference_data_offset ({reference_data_offset}) does not exactly follow component table ({expected_reference_data_offset})"
        )));
    }
    if reference_data_offset > entry_table_offset {
        return Err(NodeError::BinaryDe(format!(
            "reference_data_offset ({reference_data_offset}) exceeds entry_table_offset ({entry_table_offset})"
        )));
    }

    let entry_offset_count = entry_count
        .checked_add(1)
        .ok_or_else(|| NodeError::BinaryDe("entry offset count overflows".to_string()))?;
    let entry_table_len = checked_read_mul(entry_offset_count, ENTRY_SIZE, "entry table")?;
    let data_offset = checked_read_add(entry_table_offset, entry_table_len, "entry table")?;
    if data_offset > data.len() {
        return Err(NodeError::BinaryDe(format!(
            "derived data offset ({data_offset}) exceeds data length ({})",
            data.len()
        )));
    }

    let reference_data = &data[reference_data_offset..entry_table_offset];
    let entry_table = &data[entry_table_offset..data_offset];
    let entries = Entries::parse(entry_table, &data[data_offset..], entry_count)?;
    let node_header_value = decode_entry_value(&entries, header.node_header_entry, "node header")?;
    let node_header: NodeHeader = acacia_binary::from_value(node_header_value)
        .map_err(|error| NodeError::BinaryDe(format!("node header: {error}")))?;

    let component_blobs =
        read_component_blobs(data, component_table_offset, component_blob_count)?;
    let mut nodes = Vec::with_capacity(node_count);
    let mut expected_component_start = 0usize;
    let mut expected_reference_offset = 0usize;

    for node_index in 0..node_count {
        let record_offset = checked_read_add(
            HEADER_SIZE,
            checked_read_mul(node_index, NODE_RECORD_SIZE, "node record")?,
            "node record",
        )?;
        let record = read_node_record(data, record_offset)?;
        let uuid = Uuid::from_bytes(record.uuid);
        let parent = if record.parent_uuid == [0; 16] {
            None
        } else {
            Some(Uuid::from_bytes(record.parent_uuid))
        };
        let name = resolve_entry_string(&entries, record.name_entry, &format!("node {uuid} name"))?;

        #[cfg(feature = "dimension-3d")]
        let mut transform_3d = None;
        #[cfg(feature = "dimension-2d")]
        let mut transform_2d = None;
        match record.transform_kind {
            TRANSFORM_KIND_NONE => {
                require_absent_entry(record.transform_entry, &format!("node {uuid} transform"))?;
            }
            TRANSFORM_KIND_3D => {
                require_present_entry(record.transform_entry, &format!("node {uuid} transform kind 3"))?;
                #[cfg(feature = "dimension-3d")]
                {
                    let value = decode_entry_value(
                        &entries,
                        record.transform_entry,
                        &format!("node {uuid} transform kind 3"),
                    )?;
                    let transform: TransformData3D = acacia_binary::from_value(value).map_err(|error| {
                        NodeError::BinaryDe(format!("node {uuid} transform kind 3: {error}"))
                    })?;
                    transform_3d = Some(transform);
                }
                #[cfg(not(feature = "dimension-3d"))]
                return Err(NodeError::BinaryDe(format!(
                    "node {uuid} transform kind 3 requires the dimension-3d engine slice"
                )));
            }
            TRANSFORM_KIND_2D => {
                require_present_entry(record.transform_entry, &format!("node {uuid} transform kind 2"))?;
                #[cfg(feature = "dimension-2d")]
                {
                    let value = decode_entry_value(
                        &entries,
                        record.transform_entry,
                        &format!("node {uuid} transform kind 2"),
                    )?;
                    let transform: TransformData2D = acacia_binary::from_value(value).map_err(|error| {
                        NodeError::BinaryDe(format!("node {uuid} transform kind 2: {error}"))
                    })?;
                    transform_2d = Some(transform);
                }
                #[cfg(not(feature = "dimension-2d"))]
                return Err(NodeError::BinaryDe(format!(
                    "node {uuid} transform kind 2 requires the dimension-2d engine slice"
                )));
            }
            other => {
                return Err(NodeError::BinaryDe(format!(
                    "node {uuid} has unsupported transform kind {other}"
                )));
            }
        }

        let dimension = read_optional_string(
            &entries,
            record.dimension_entry,
            &format!("node {uuid} dimension"),
        )?;
        let scripts = if record.scripts_entry == ABSENT_ENTRY {
            acacia_binary::Table::new()
        } else {
            let site = format!("node {uuid} scripts");
            let bytes = resolve_entry(&entries, record.scripts_entry, &site)?;
            read_scripts_blob(bytes, &entries)
                .map_err(|error| NodeError::BinaryDe(format!("{site}: {error}")))?
        };
        let instance = read_optional_string(
            &entries,
            record.instance_entry,
            &format!("node {uuid} instance"),
        )?;
        let overrides = if record.overrides_entry == ABSENT_ENTRY {
            None
        } else {
            let site = format!("node {uuid} overrides");
            match decode_entry_value(&entries, record.overrides_entry, &site)? {
                acacia_binary::Value::Table(table) => Some(table),
                _ => {
                    return Err(NodeError::BinaryDe(format!(
                        "{site}: payload is not a table"
                    )));
                }
            }
        };

        let component_start = usize::try_from(record.component_start).map_err(|_| {
            NodeError::BinaryDe(format!("node {uuid} component start is not addressable"))
        })?;
        let component_count = usize::try_from(record.component_count).map_err(|_| {
            NodeError::BinaryDe(format!("node {uuid} component count is not addressable"))
        })?;
        let component_end = component_start.checked_add(component_count).ok_or_else(|| {
            NodeError::BinaryDe(format!("node {uuid} component range overflows"))
        })?;
        if component_start != expected_component_start {
            return Err(NodeError::BinaryDe(format!(
                "node {uuid} component range starts at {component_start}, expected {expected_component_start}"
            )));
        }
        if component_end > component_blobs.len() {
            return Err(NodeError::BinaryDe(format!(
                "node {uuid} component range {component_start}..{component_end} exceeds component blob count {}",
                component_blobs.len()
            )));
        }
        expected_component_start = component_end;

        let mut components = acacia_binary::Table::new();
        for (component_index, blob) in component_blobs[component_start..component_end]
            .iter()
            .enumerate()
        {
            let descriptor_index = component_start + component_index;
            let type_site = format!("node {uuid} component descriptor {descriptor_index} type");
            let type_name = resolve_entry_string(&entries, blob.type_name_entry, &type_site)?;
            let value_site = format!("node {uuid} component {type_name:?}");
            let value = decode_entry_value(&entries, blob.data_entry, &value_site)?;
            if components.insert(type_name.clone(), value).is_some() {
                return Err(NodeError::BinaryDe(format!(
                    "node {uuid} contains duplicate component key {type_name:?}"
                )));
            }
        }

        let refs_offset = usize::try_from(record.refs_offset).map_err(|_| {
            NodeError::BinaryDe(format!("node {uuid} references offset is not addressable"))
        })?;
        let refs_len = usize::try_from(record.refs_len).map_err(|_| {
            NodeError::BinaryDe(format!("node {uuid} references length is not addressable"))
        })?;
        let refs = if refs_len == 0 {
            validate_absent_offset(refs_offset, &format!("node {uuid} references"))?;
            SerializedReferenceTable::new()
        } else {
            if refs_offset != expected_reference_offset {
                return Err(NodeError::BinaryDe(format!(
                    "node {uuid} reference table starts at {refs_offset}, expected {expected_reference_offset}"
                )));
            }
            let end = refs_offset.checked_add(refs_len).ok_or_else(|| {
                NodeError::BinaryDe(format!("node {uuid} reference range overflows"))
            })?;
            let bytes = reference_data.get(refs_offset..end).ok_or_else(|| {
                NodeError::BinaryDe(format!(
                    "node {uuid} reference range exceeds reference-data section"
                ))
            })?;
            expected_reference_offset = end;
            decode_reference_table(bytes)
                .map_err(|error| NodeError::BinaryDe(format!("node {uuid} references: {error}")))?
        };

        nodes.push(NodeData {
            id: uuid,
            name,
            order: record.order,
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

    if expected_component_start != component_blobs.len() {
        return Err(NodeError::BinaryDe(
            "component table contains unreferenced descriptors".to_string(),
        ));
    }
    if expected_reference_offset != reference_data.len() {
        return Err(NodeError::BinaryDe(
            "reference-data section contains unreferenced bytes".to_string(),
        ));
    }
    entries.finish()?;
    Ok(NodeFile {
        header: node_header,
        nodes,
    })
}

fn decode_entry_value(
    entries: &Entries<'_>,
    index: u32,
    site: &str,
) -> Result<acacia_binary::Value, NodeError> {
    let bytes = resolve_entry(entries, index, site)?;
    decode_packed_value(bytes, entries)
        .map_err(|error| NodeError::BinaryDe(format!("{site}: {error}")))
}

fn resolve_entry<'a>(
    entries: &Entries<'a>,
    index: u32,
    site: &str,
) -> Result<&'a [u8], NodeError> {
    entries
        .resolve(index)
        .map_err(|error| NodeError::BinaryDe(format!("{site}: {error}")))
}

fn resolve_entry_string(
    entries: &Entries<'_>,
    index: u32,
    site: &str,
) -> Result<String, NodeError> {
    entries
        .resolve_string(index)
        .map_err(|error| NodeError::BinaryDe(format!("{site}: {error}")))
}

fn read_optional_string(
    entries: &Entries<'_>,
    index: u32,
    site: &str,
) -> Result<Option<String>, NodeError> {
    if index == ABSENT_ENTRY {
        Ok(None)
    } else {
        resolve_entry_string(entries, index, site).map(Some)
    }
}

fn require_absent_entry(index: u32, site: &str) -> Result<(), NodeError> {
    if index != ABSENT_ENTRY {
        return Err(NodeError::BinaryDe(format!(
            "{site}: absent payload must use u32::MAX, found entry index {index}"
        )));
    }
    Ok(())
}

fn require_present_entry(index: u32, site: &str) -> Result<(), NodeError> {
    if index == ABSENT_ENTRY {
        return Err(NodeError::BinaryDe(format!(
            "{site}: present payload uses the absent u32::MAX sentinel"
        )));
    }
    Ok(())
}

fn validate_absent_offset(offset: usize, site: &str) -> Result<(), NodeError> {
    if offset != 0 {
        return Err(NodeError::BinaryDe(format!(
            "{site}: absent payload has nonzero offset {offset}"
        )));
    }
    Ok(())
}

fn read_usize_u64(value: u64, label: &str) -> Result<usize, NodeError> {
    usize::try_from(value)
        .map_err(|_| NodeError::BinaryDe(format!("{label} is not addressable on this platform")))
}

fn checked_read_add(left: usize, right: usize, label: &str) -> Result<usize, NodeError> {
    left.checked_add(right)
        .ok_or_else(|| NodeError::BinaryDe(format!("{label} end overflows")))
}

fn checked_read_mul(count: usize, size: usize, label: &str) -> Result<usize, NodeError> {
    count
        .checked_mul(size)
        .ok_or_else(|| NodeError::BinaryDe(format!("{label} size overflows")))
}
