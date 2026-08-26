pub fn read_binary(data: &[u8]) -> Result<NodeFile, NodeError> {
    read_binary_inner(data).map_err(|fault| NodeError::BinaryDe(fault.to_string()))
}

fn read_binary_inner(data: &[u8]) -> Result<NodeFile, ReadFault<'_>> {
    let header = read_binary_header(data)?;
    if header.magic != MAGIC {
        return Err(ReadFault::Static("invalid magic bytes"));
    }
    if header.version != BINARY_FORMAT {
        return Err(ReadFault::UnsupportedPackedNodeFormat {
            version: header.version,
        });
    }
    read_binary_body(data, header)
}

fn read_binary_body(data: &[u8], header: BinaryHeader) -> Result<NodeFile, ReadFault<'_>> {
    let node_count = usize::try_from(header.node_count)
        .map_err(|_| ReadFault::Static("node count is not addressable"))?;
    let component_blob_count = usize::try_from(header.component_blob_count)
        .map_err(|_| ReadFault::Static("component count is not addressable"))?;
    let entry_count = usize::try_from(header.entry_count)
        .map_err(|_| ReadFault::Static("entry count is not addressable"))?;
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
        return Err(ReadFault::ReferenceDataOffsetMismatch {
            actual: reference_data_offset,
            expected: expected_reference_data_offset,
        });
    }
    if reference_data_offset > entry_table_offset {
        return Err(ReadFault::ReferenceDataOffsetExceedsEntryTable {
            reference_data_offset,
            entry_table_offset,
        });
    }

    let entry_offset_count = entry_count
        .checked_add(1)
        .ok_or(ReadFault::Static("entry offset count overflows"))?;
    let entry_table_len = checked_read_mul(entry_offset_count, ENTRY_SIZE, "entry table")?;
    let data_offset = checked_read_add(entry_table_offset, entry_table_len, "entry table")?;
    if data_offset > data.len() {
        return Err(ReadFault::DerivedDataOffsetExceedsLength {
            offset: data_offset,
            len: data.len(),
        });
    }

    let reference_data = &data[reference_data_offset..entry_table_offset];
    let entry_table = &data[entry_table_offset..data_offset];
    let entries = Entries::parse(entry_table, &data[data_offset..], entry_count)?;
    let node_header_value = decode_entry_value(
        &entries,
        header.node_header_entry,
        ReadContext::Label("node header"),
    )?;
    let node_header: NodeHeader = acacia_binary::from_value(node_header_value)
        .map_err(|error| ReadFault::Context {
            context: ReadContext::Label("node header"),
            issue: ReadContextIssue::Value(error),
        })?;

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
        let name =
            resolve_entry_string(&entries, record.name_entry, ReadContext::NodeName(uuid))?;

        #[cfg(feature = "dimension-3d")]
        let mut transform_3d = None;
        #[cfg(feature = "dimension-2d")]
        let mut transform_2d = None;
        match record.transform_kind {
            TRANSFORM_KIND_NONE => {
                require_absent_entry(
                    record.transform_entry,
                    ReadContext::NodeTransform {
                        node: uuid,
                        kind: None,
                    },
                )?;
            }
            TRANSFORM_KIND_3D => {
                let context = ReadContext::NodeTransform {
                    node: uuid,
                    kind: Some(TRANSFORM_KIND_3D),
                };
                require_present_entry(record.transform_entry, context)?;
                #[cfg(feature = "dimension-3d")]
                {
                    let value = decode_entry_value(&entries, record.transform_entry, context)?;
                    let transform: TransformData3D = acacia_binary::from_value(value).map_err(
                        |error| ReadFault::Context {
                            context,
                            issue: ReadContextIssue::Value(error),
                        },
                    )?;
                    transform_3d = Some(transform);
                }
                #[cfg(not(feature = "dimension-3d"))]
                return Err(ReadFault::TransformSliceUnavailable {
                    node: uuid,
                    kind: TRANSFORM_KIND_3D,
                });
            }
            TRANSFORM_KIND_2D => {
                let context = ReadContext::NodeTransform {
                    node: uuid,
                    kind: Some(TRANSFORM_KIND_2D),
                };
                require_present_entry(record.transform_entry, context)?;
                #[cfg(feature = "dimension-2d")]
                {
                    let value = decode_entry_value(&entries, record.transform_entry, context)?;
                    let transform: TransformData2D = acacia_binary::from_value(value).map_err(
                        |error| ReadFault::Context {
                            context,
                            issue: ReadContextIssue::Value(error),
                        },
                    )?;
                    transform_2d = Some(transform);
                }
                #[cfg(not(feature = "dimension-2d"))]
                return Err(ReadFault::TransformSliceUnavailable {
                    node: uuid,
                    kind: TRANSFORM_KIND_2D,
                });
            }
            other => {
                return Err(ReadFault::UnsupportedTransformKind {
                    node: uuid,
                    kind: other,
                });
            }
        }

        let dimension = read_optional_string(
            &entries,
            record.dimension_entry,
            ReadContext::NodeDimension(uuid),
        )?;
        let scripts = if record.scripts_entry == ABSENT_ENTRY {
            acacia_binary::Table::new()
        } else {
            let context = ReadContext::NodeScripts(uuid);
            let bytes = resolve_entry(&entries, record.scripts_entry, context)?;
            read_scripts_blob(bytes, &entries, context)?
        };
        let instance = read_optional_string(
            &entries,
            record.instance_entry,
            ReadContext::NodeInstance(uuid),
        )?;
        let overrides = if record.overrides_entry == ABSENT_ENTRY {
            None
        } else {
            let context = ReadContext::NodeOverrides(uuid);
            match decode_entry_value(&entries, record.overrides_entry, context)? {
                acacia_binary::Value::Table(table) => Some(table),
                _ => {
                    return Err(ReadFault::Context {
                        context,
                        issue: ReadContextIssue::Static("payload is not a table"),
                    });
                }
            }
        };

        let component_start = usize::try_from(record.component_start).map_err(|_| {
            ReadFault::ComponentFieldNotAddressable {
                node: uuid,
                field: "start",
            }
        })?;
        let component_count = usize::try_from(record.component_count).map_err(|_| {
            ReadFault::ComponentFieldNotAddressable {
                node: uuid,
                field: "count",
            }
        })?;
        let component_end = component_start
            .checked_add(component_count)
            .ok_or(ReadFault::ComponentRangeOverflow { node: uuid })?;
        if component_start != expected_component_start {
            return Err(ReadFault::ComponentRangeStartMismatch {
                node: uuid,
                actual: component_start,
                expected: expected_component_start,
            });
        }
        if component_end > component_blobs.len() {
            return Err(ReadFault::ComponentRangeExceedsCount {
                node: uuid,
                start: component_start,
                end: component_end,
                count: component_blobs.len(),
            });
        }
        expected_component_start = component_end;

        let mut components = acacia_binary::Table::new();
        for (component_index, blob) in component_blobs[component_start..component_end]
            .iter()
            .enumerate()
        {
            let descriptor_index = component_start + component_index;
            let type_name = resolve_entry_str(
                &entries,
                blob.type_name_entry,
                ReadContext::NodeComponentDescriptorType {
                    node: uuid,
                    descriptor: descriptor_index,
                },
            )?;
            let value = decode_entry_value(
                &entries,
                blob.data_entry,
                ReadContext::NodeComponent {
                    node: uuid,
                    type_name,
                },
            )?;
            if components.insert(type_name.to_string(), value).is_some() {
                return Err(ReadFault::DuplicateComponent {
                    node: uuid,
                    type_name,
                });
            }
        }

        let refs_offset = usize::try_from(record.refs_offset).map_err(|_| {
            ReadFault::ReferenceFieldNotAddressable {
                node: uuid,
                field: "offset",
            }
        })?;
        let refs_len = usize::try_from(record.refs_len).map_err(|_| {
            ReadFault::ReferenceFieldNotAddressable {
                node: uuid,
                field: "length",
            }
        })?;
        let refs = if refs_len == 0 {
            validate_absent_offset(refs_offset, ReadContext::NodeReferences(uuid))?;
            SerializedReferenceTable::new()
        } else {
            if refs_offset != expected_reference_offset {
                return Err(ReadFault::ReferenceTableStartMismatch {
                    node: uuid,
                    actual: refs_offset,
                    expected: expected_reference_offset,
                });
            }
            let end = refs_offset
                .checked_add(refs_len)
                .ok_or(ReadFault::ReferenceRangeOverflow { node: uuid })?;
            let bytes = reference_data
                .get(refs_offset..end)
                .ok_or(ReadFault::ReferenceRangeExceedsSection { node: uuid })?;
            expected_reference_offset = end;
            decode_reference_table(bytes)
                .map_err(|fault| fault.in_node_references(uuid))?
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

    // Both of these, like the entry-table bitmap, catch a writer that emitted
    // bytes no node points at. Build-time invariants, not load-time safety:
    // the bounds checks above already keep a malformed file from reading out
    // of range. A player build does not pay for them.
    #[cfg(any(debug_assertions, feature = "authoring", all(test, feature = "std")))]
    {
        if expected_component_start != component_blobs.len() {
            return Err(ReadFault::Static(
                "component table contains unreferenced descriptors",
            ));
        }
        if expected_reference_offset != reference_data.len() {
            return Err(ReadFault::Static(
                "reference-data section contains unreferenced bytes",
            ));
        }
    }
    entries.finish()?;
    Ok(NodeFile {
        header: node_header,
        nodes,
    })
}

fn decode_entry_value<'a>(
    entries: &Entries<'a>,
    index: u32,
    context: ReadContext<'a>,
) -> Result<acacia_binary::Value, ReadFault<'a>> {
    let bytes = resolve_entry(entries, index, context)?;
    decode_packed_value(bytes, entries).map_err(|error| ReadFault::Context {
        context,
        issue: ReadContextIssue::Binary(error),
    })
}

fn resolve_entry<'a>(
    entries: &Entries<'a>,
    index: u32,
    context: ReadContext<'a>,
) -> Result<&'a [u8], ReadFault<'a>> {
    entries.resolve(index).map_err(|error| ReadFault::Context {
        context,
        issue: ReadContextIssue::Binary(error),
    })
}

fn resolve_entry_str<'a>(
    entries: &Entries<'a>,
    index: u32,
    context: ReadContext<'a>,
) -> Result<&'a str, ReadFault<'a>> {
    let bytes = resolve_entry(entries, index, context)?;
    core::str::from_utf8(bytes).map_err(|error| ReadFault::Context {
        context,
        issue: ReadContextIssue::EntryUtf8 { index, error },
    })
}

fn resolve_entry_string<'a>(
    entries: &Entries<'a>,
    index: u32,
    context: ReadContext<'a>,
) -> Result<String, ReadFault<'a>> {
    resolve_entry_str(entries, index, context).map(ToString::to_string)
}

fn read_optional_string<'a>(
    entries: &Entries<'a>,
    index: u32,
    context: ReadContext<'a>,
) -> Result<Option<String>, ReadFault<'a>> {
    if index == ABSENT_ENTRY {
        Ok(None)
    } else {
        resolve_entry_string(entries, index, context).map(Some)
    }
}

fn require_absent_entry<'a>(
    index: u32,
    context: ReadContext<'a>,
) -> Result<(), ReadFault<'a>> {
    if index != ABSENT_ENTRY {
        return Err(ReadFault::Context {
            context,
            issue: ReadContextIssue::AbsentEntry { index },
        });
    }
    Ok(())
}

fn require_present_entry<'a>(
    index: u32,
    context: ReadContext<'a>,
) -> Result<(), ReadFault<'a>> {
    if index == ABSENT_ENTRY {
        return Err(ReadFault::Context {
            context,
            issue: ReadContextIssue::PresentEntryAbsent,
        });
    }
    Ok(())
}

fn validate_absent_offset<'a>(
    offset: usize,
    context: ReadContext<'a>,
) -> Result<(), ReadFault<'a>> {
    if offset != 0 {
        return Err(ReadFault::Context {
            context,
            issue: ReadContextIssue::NonzeroOffset { offset },
        });
    }
    Ok(())
}

fn read_usize_u64<'a>(value: u64, label: &'static str) -> Result<usize, ReadFault<'a>> {
    usize::try_from(value).map_err(|_| ReadFault::NotAddressable { label })
}

fn checked_read_add<'a>(
    left: usize,
    right: usize,
    label: &'static str,
) -> Result<usize, ReadFault<'a>> {
    left.checked_add(right)
        .ok_or(ReadFault::EndOverflow { label })
}

fn checked_read_mul<'a>(
    count: usize,
    size: usize,
    label: &'static str,
) -> Result<usize, ReadFault<'a>> {
    count
        .checked_mul(size)
        .ok_or(ReadFault::SizeOverflow { label })
}
