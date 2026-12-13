use alloc::format;
use alloc::string::ToString;
use alloc::vec::Vec;

use uuid::Uuid;

use crate::error::NodeError;
use crate::file::NodeFile;

use super::entries::EntryBuilder;
#[cfg(feature = "dimension-2d")]
use super::layout::TRANSFORM_KIND_2D;
#[cfg(feature = "dimension-3d")]
use super::layout::TRANSFORM_KIND_3D;
use super::layout::{
    ABSENT_ENTRY, BinaryComponentBlob, BinaryHeader, BinaryNodeRecord, COMPONENT_BLOB_SIZE, ENTRY_SIZE,
    FIELD_DIMENSION, FIELD_INSTANCE, FIELD_ORDER, FIELD_OVERRIDES, FIELD_PARENT, FIELD_REFS, FIELD_SCRIPTS,
    FIELD_TRANSFORM, FIELD_TRANSFORM_KIND, HEADER_SIZE, MAGIC, NO_PARENT, TRANSFORM_KIND_NONE, node_record_stride,
};
#[cfg(feature = "node-references")]
use super::references::encode_reference_table;
use super::scripts::write_scripts_blob;
use super::value_intern::{ValueStringCounts, encode_packed_value};

/// Serialize a `NodeFile` to the archetype-aligned binary format.
///
/// Layout:
/// 1. Fixed-size header, carrying the field mask and the file-wide defaults
/// 2. Node records, fixed-stride within a file, width set by the field mask
/// 3. Component blob descriptors
/// 4. Concatenated per-node serialized-reference-table blobs
/// 5. Entry offsets, including the terminal data-length sentinel
/// 6. Concatenated entry data
pub fn write_binary(tree: &NodeFile) -> Result<Vec<u8>, NodeError> {
    #[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
    for node in &tree.nodes {
        if node.transform_2d.is_some() && node.transform_3d.is_some() {
            return Err(NodeError::BinarySer(format!(
                "node {} has both 2D and 3D transform data",
                node.id
            )));
        }
    }
    crate::load::format::validate_node_file(tree)?;

    let node_header_value =
        acacia_binary::to_value(&tree.header).map_err(|error| NodeError::BinarySer(error.to_string()))?;
    let prepared_transforms = prepare_transforms(tree)?;
    let value_counts = count_value_strings(tree, &node_header_value, &prepared_transforms);

    let node_indices = index_nodes(tree)?;
    let mut entries = EntryBuilder::new();
    let mut node_records = Vec::with_capacity(tree.nodes.len());
    let mut component_blobs = Vec::new();
    // Immutable and empty without the capability: a tree carrying references
    // is rejected below rather than written without them.
    #[cfg_attr(not(feature = "node-references"), allow(unused_mut))]
    let mut reference_data = Vec::new();

    for (node, (transform_kind, transform)) in tree.nodes.iter().zip(&prepared_transforms) {
        let name_entry = entries.add(&node.name)?;
        let transform_entry = match transform {
            Some(value) => {
                let bytes = encode_packed_value(value, &value_counts, &mut entries)?;
                entries.add_bytes(&bytes)?
            }
            None => ABSENT_ENTRY,
        };
        let dimension_entry = match &node.dimension {
            Some(dimension) => entries.add(dimension)?,
            None => ABSENT_ENTRY,
        };
        let scripts_entry = if node.scripts.is_empty() {
            ABSENT_ENTRY
        } else {
            let bytes = write_scripts_blob(&node.scripts, &value_counts, &mut entries)?;
            entries.add_bytes(&bytes)?
        };
        let instance_entry = match &node.instance {
            Some(path) => entries.add(path)?,
            None => ABSENT_ENTRY,
        };
        let overrides_entry = match &node.overrides {
            Some(table) => {
                let value = acacia_binary::Value::Table(table.clone());
                let bytes = encode_packed_value(&value, &value_counts, &mut entries)?;
                entries.add_bytes(&bytes)?
            }
            None => ABSENT_ENTRY,
        };

        let component_start_usize = component_blobs.len();
        for (type_name, value) in &node.components {
            let type_name_entry = entries.add(type_name)?;
            let bytes = encode_packed_value(value, &value_counts, &mut entries)?;
            let data_entry = entries.add_bytes(&bytes)?;
            component_blobs.push(BinaryComponentBlob {
                type_name_entry,
                data_entry,
            });
        }
        let component_count = u32::try_from(component_blobs.len() - component_start_usize)
            .map_err(|_| NodeError::BinarySer("node component count exceeds u32::MAX".to_string()))?;

        // Refuse to write a tree if its reference tables cannot be encoded.
        #[cfg(not(feature = "node-references"))]
        if !node.refs.is_empty() {
            return Err(NodeError::BinarySer(format!(
                "node {} carries serialized reference tables, which requires the \
                 node-references capability",
                node.id
            )));
        }
        #[cfg(not(feature = "node-references"))]
        let refs_len = 0u32;
        #[cfg(feature = "node-references")]
        let refs_len = if node.refs.is_empty() {
            0
        } else {
            let encoded = encode_reference_table(&node.refs)?;
            let len = u32::try_from(encoded.len())
                .map_err(|_| NodeError::BinarySer("serialized reference table exceeds 4 GiB".to_string()))?;
            let section_len = checked_section_add(reference_data.len(), encoded.len(), "reference-data section")?;
            u32::try_from(section_len)
                .map_err(|_| NodeError::BinarySer("reference-data section exceeds 4 GiB".to_string()))?;
            reference_data.extend_from_slice(&encoded);
            len
        };

        let parent_index = match node.parent {
            None => NO_PARENT,
            Some(parent) => *node_indices
                .get(&parent)
                .ok_or_else(|| NodeError::BinarySer(format!("node {} parent {parent} is not in this file", node.id)))?,
        };

        node_records.push(BinaryNodeRecord {
            uuid: *node.id.as_bytes(),
            parent_index,
            name_entry,
            component_count,
            order: node.order,
            transform_entry,
            scripts_entry,
            instance_entry,
            overrides_entry,
            dimension_entry,
            refs_len,
            transform_kind: *transform_kind,
        });
    }

    let node_header_bytes = encode_packed_value(&node_header_value, &value_counts, &mut entries)?;
    let node_header_entry = entries.add_bytes(&node_header_bytes)?;
    let node_count = u32::try_from(node_records.len())
        .map_err(|_| NodeError::BinarySer("node count exceeds u32::MAX".to_string()))?;
    let component_blob_count = u32::try_from(component_blobs.len())
        .map_err(|_| NodeError::BinarySer("component blob count exceeds u32::MAX".to_string()))?;
    let entry_count = entries.count()?;

    let (field_mask, default_dimension_entry, default_transform_kind) = derive_field_mask(&node_records);
    let stride = node_record_stride(field_mask);
    let node_table_len = checked_section_mul(node_records.len(), stride, "node table")?;
    let component_table_len = checked_section_mul(component_blobs.len(), COMPONENT_BLOB_SIZE, "component table")?;
    let reference_data_offset = checked_section_add(HEADER_SIZE, node_table_len, "node table")?;
    let reference_data_offset = checked_section_add(reference_data_offset, component_table_len, "component table")?;
    let entry_table_offset =
        checked_section_add(reference_data_offset, reference_data.len(), "reference-data section")?;
    let entry_offset_count = usize::try_from(entry_count)
        .map_err(|_| NodeError::BinarySer("entry count is not addressable".to_string()))?
        .checked_add(1)
        .ok_or_else(|| NodeError::BinarySer("entry offset count overflows".to_string()))?;
    let entry_table_len = checked_section_mul(entry_offset_count, ENTRY_SIZE, "entry table")?;
    let data_offset = checked_section_add(entry_table_offset, entry_table_len, "entry table")?;
    let total_size = checked_section_add(data_offset, entries.data().len(), "entry data")?;

    let header = BinaryHeader {
        magic: MAGIC,
        node_count,
        component_blob_count,
        entry_count,
        node_header_entry,
        field_mask,
        default_dimension_entry,
        default_transform_kind: u32::from(default_transform_kind),
        entry_table_offset: u32::try_from(entry_table_offset)
            .map_err(|_| NodeError::BinarySer("entry_table_offset exceeds 4 GiB".to_string()))?,
    };

    let mut output = Vec::with_capacity(total_size);
    write_header(&mut output, &header);
    for record in &node_records {
        write_node_record(&mut output, record, field_mask);
    }
    for blob in &component_blobs {
        output.extend_from_slice(&blob.type_name_entry.to_le_bytes());
        output.extend_from_slice(&blob.data_entry.to_le_bytes());
    }
    debug_assert_eq!(output.len(), reference_data_offset);
    output.extend_from_slice(&reference_data);
    debug_assert_eq!(output.len(), entry_table_offset);
    entries.write_offsets(&mut output)?;
    debug_assert_eq!(output.len(), data_offset);
    output.extend_from_slice(entries.data());
    debug_assert_eq!(output.len(), total_size);
    Ok(output)
}

/// Map each node's UUID to its record index, so a parent costs four bytes
/// instead of a repeated UUID. `validate_node_file` has already rejected
/// duplicate IDs and parents from outside the file, so every lookup resolves.
fn index_nodes(tree: &NodeFile) -> Result<std::collections::HashMap<Uuid, u32>, NodeError> {
    if tree.nodes.len() >= NO_PARENT as usize {
        return Err(NodeError::BinarySer(
            "node count must be less than u32::MAX".to_string(),
        ));
    }
    let mut indices = std::collections::HashMap::with_capacity(tree.nodes.len());
    for (index, node) in tree.nodes.iter().enumerate() {
        let index =
            u32::try_from(index).map_err(|_| NodeError::BinarySer("node index exceeds u32::MAX".to_string()))?;
        indices.insert(node.id, index);
    }
    Ok(indices)
}

/// Decide which optional fields this file stores per node. A field earns its
/// place by varying: one that holds the same value on every node moves to the
/// header, or to the constant the reader already substitutes for it.
fn derive_field_mask(records: &[BinaryNodeRecord]) -> (u32, u32, u8) {
    let default_dimension_entry = records.first().map_or(ABSENT_ENTRY, |record| record.dimension_entry);
    let default_transform_kind = records
        .first()
        .map_or(TRANSFORM_KIND_NONE, |record| record.transform_kind);
    let mut mask = 0;
    for record in records {
        if record.parent_index != NO_PARENT {
            mask |= FIELD_PARENT;
        }
        if record.transform_entry != ABSENT_ENTRY {
            mask |= FIELD_TRANSFORM;
        }
        if record.scripts_entry != ABSENT_ENTRY {
            mask |= FIELD_SCRIPTS;
        }
        if record.order != 0 {
            mask |= FIELD_ORDER;
        }
        if record.instance_entry != ABSENT_ENTRY {
            mask |= FIELD_INSTANCE;
        }
        if record.overrides_entry != ABSENT_ENTRY {
            mask |= FIELD_OVERRIDES;
        }
        if record.dimension_entry != default_dimension_entry {
            mask |= FIELD_DIMENSION;
        }
        if record.refs_len != 0 {
            mask |= FIELD_REFS;
        }
        if record.transform_kind != default_transform_kind {
            mask |= FIELD_TRANSFORM_KIND;
        }
    }
    (mask, default_dimension_entry, default_transform_kind)
}

fn prepare_transforms(tree: &NodeFile) -> Result<Vec<(u8, Option<acacia_binary::Value>)>, NodeError> {
    let mut prepared = Vec::with_capacity(tree.nodes.len());
    #[cfg_attr(
        not(any(feature = "dimension-2d", feature = "dimension-3d")),
        allow(unused_variables)
    )]
    for node in &tree.nodes {
        #[allow(unused_mut)]
        let mut kind = TRANSFORM_KIND_NONE;
        #[allow(unused_mut)]
        let mut value = None;
        #[cfg(feature = "dimension-2d")]
        if let Some(transform) = &node.transform_2d {
            kind = TRANSFORM_KIND_2D;
            value = Some(acacia_binary::to_value(transform).map_err(|error| NodeError::BinarySer(error.to_string()))?);
        }
        #[cfg(feature = "dimension-3d")]
        if let Some(transform) = &node.transform_3d {
            kind = TRANSFORM_KIND_3D;
            value = Some(acacia_binary::to_value(transform).map_err(|error| NodeError::BinarySer(error.to_string()))?);
        }
        prepared.push((kind, value));
    }
    Ok(prepared)
}

fn count_value_strings(
    tree: &NodeFile,
    node_header: &acacia_binary::Value,
    transforms: &[(u8, Option<acacia_binary::Value>)],
) -> ValueStringCounts {
    let mut counts = ValueStringCounts::new();
    counts.count_value(node_header);
    for (node, (_, transform)) in tree.nodes.iter().zip(transforms) {
        if let Some(transform) = transform {
            counts.count_value(transform);
        }
        counts.count_table(&node.scripts);
        if let Some(overrides) = &node.overrides {
            counts.count_table(overrides);
        }
        for component in node.components.values() {
            counts.count_value(component);
        }
    }
    counts
}

fn checked_section_add(left: usize, right: usize, label: &str) -> Result<usize, NodeError> {
    left.checked_add(right)
        .ok_or_else(|| NodeError::BinarySer(format!("{label} end overflows")))
}

fn checked_section_mul(count: usize, size: usize, label: &str) -> Result<usize, NodeError> {
    count
        .checked_mul(size)
        .ok_or_else(|| NodeError::BinarySer(format!("{label} size overflows")))
}

pub(super) fn write_header(output: &mut Vec<u8>, header: &BinaryHeader) {
    output.extend_from_slice(&header.magic);
    output.extend_from_slice(&header.node_count.to_le_bytes());
    output.extend_from_slice(&header.component_blob_count.to_le_bytes());
    output.extend_from_slice(&header.entry_count.to_le_bytes());
    output.extend_from_slice(&header.node_header_entry.to_le_bytes());
    output.extend_from_slice(&header.field_mask.to_le_bytes());
    output.extend_from_slice(&header.default_dimension_entry.to_le_bytes());
    output.extend_from_slice(&header.default_transform_kind.to_le_bytes());
    output.extend_from_slice(&header.entry_table_offset.to_le_bytes());
}

/// Emit the present fields in the order [`super::read_layout::read_node_record`] walks them.
pub(super) fn write_node_record(output: &mut Vec<u8>, record: &BinaryNodeRecord, mask: u32) {
    output.extend_from_slice(&record.uuid);
    if mask & FIELD_PARENT != 0 {
        output.extend_from_slice(&record.parent_index.to_le_bytes());
    }
    output.extend_from_slice(&record.name_entry.to_le_bytes());
    output.extend_from_slice(&record.component_count.to_le_bytes());
    if mask & FIELD_TRANSFORM != 0 {
        output.extend_from_slice(&record.transform_entry.to_le_bytes());
    }
    if mask & FIELD_SCRIPTS != 0 {
        output.extend_from_slice(&record.scripts_entry.to_le_bytes());
    }
    if mask & FIELD_ORDER != 0 {
        output.extend_from_slice(&record.order.to_le_bytes());
    }
    if mask & FIELD_INSTANCE != 0 {
        output.extend_from_slice(&record.instance_entry.to_le_bytes());
    }
    if mask & FIELD_OVERRIDES != 0 {
        output.extend_from_slice(&record.overrides_entry.to_le_bytes());
    }
    if mask & FIELD_DIMENSION != 0 {
        output.extend_from_slice(&record.dimension_entry.to_le_bytes());
    }
    if mask & FIELD_REFS != 0 {
        output.extend_from_slice(&record.refs_len.to_le_bytes());
    }
    if mask & FIELD_TRANSFORM_KIND != 0 {
        output.push(record.transform_kind);
    }
}
