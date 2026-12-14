use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;

use uuid::Uuid;

use super::layout::{
    ABSENT_ENTRY, BinaryHeader, BinaryNodeRecord, FIELD_REFS, HEADER_SIZE, MAGIC, NO_PARENT, TRANSFORM_KIND_NONE,
    node_record_stride,
};
use super::read::read_binary;
use super::write::{write_header, write_node_record};

/// One node whose record claims a serialized reference table, assembled
/// from the format's own constants rather than from the writer: a build
/// without the capability has no encoder to make one with, and this file
/// has to exist in both configurations for the gate to be testable at all.
fn packed_node_carrying_a_reference_table() -> Vec<u8> {
    let mut header = acacia_binary::Table::new();
    header.insert(
        "id".to_string(),
        acacia_binary::Value::String(Uuid::from_u128(1).to_string()),
    );
    header.insert(
        "name".to_string(),
        acacia_binary::Value::String("references".to_string()),
    );
    header.insert(
        "format_version".to_string(),
        acacia_binary::Value::Integer(i64::from(crate::NODE_FILE_FORMAT)),
    );
    let encoded_header = acacia_binary::binary_value::encode(&acacia_binary::Value::Table(header)).unwrap();

    // count, then one entry: rid, type id, fixed length, dynamic count, payload.
    let mut reference_data = 1u32.to_le_bytes().to_vec();
    reference_data.extend_from_slice(&1u64.to_le_bytes());
    reference_data.extend_from_slice(&7u64.to_le_bytes());
    reference_data.extend_from_slice(&4u32.to_le_bytes());
    reference_data.extend_from_slice(&0u32.to_le_bytes());
    reference_data.extend_from_slice(&[1, 2, 3, 4]);

    let mut entry_data = Vec::new();
    let mut entry_offsets = vec![0u32];
    for payload in [b"root".as_slice(), &encoded_header[6..]] {
        entry_data.extend_from_slice(payload);
        entry_offsets.push(u32::try_from(entry_data.len()).unwrap());
    }
    let mask = FIELD_REFS;
    let entry_table_offset = HEADER_SIZE + node_record_stride(mask) + reference_data.len();

    let mut bytes = Vec::new();
    write_header(
        &mut bytes,
        &BinaryHeader {
            magic: MAGIC,
            node_count: 1,
            component_blob_count: 0,
            entry_count: 2,
            node_header_entry: 1,
            field_mask: mask,
            default_dimension_entry: ABSENT_ENTRY,
            default_transform_kind: u32::from(TRANSFORM_KIND_NONE),
            entry_table_offset: u32::try_from(entry_table_offset).unwrap(),
        },
    );
    write_node_record(
        &mut bytes,
        &BinaryNodeRecord {
            uuid: *Uuid::from_u128(2).as_bytes(),
            parent_index: NO_PARENT,
            name_entry: 0,
            component_count: 0,
            order: 0,
            transform_entry: ABSENT_ENTRY,
            scripts_entry: ABSENT_ENTRY,
            instance_entry: ABSENT_ENTRY,
            overrides_entry: ABSENT_ENTRY,
            dimension_entry: ABSENT_ENTRY,
            refs_len: u32::try_from(reference_data.len()).unwrap(),
            transform_kind: TRANSFORM_KIND_NONE,
        },
        mask,
    );
    bytes.extend_from_slice(&reference_data);
    assert_eq!(bytes.len(), entry_table_offset);
    for offset in entry_offsets {
        bytes.extend_from_slice(&offset.to_le_bytes());
    }
    bytes.extend_from_slice(&entry_data);
    bytes
}

#[test]
fn a_packed_reference_table_needs_the_reference_capability() {
    let bytes = packed_node_carrying_a_reference_table();
    #[cfg(feature = "node-references")]
    {
        let file = read_binary(&bytes).unwrap();
        assert_eq!(file.nodes[0].refs.len(), 1);
    }
    // The reference section is rejected as a whole, at the header, rather
    // than at the first node that points into it: a build with no codec has
    // nothing to say about the bytes beyond that they are there.
    #[cfg(not(feature = "node-references"))]
    {
        let error = read_binary(&bytes).unwrap_err().to_string();
        assert!(error.contains("node-references"), "{error}");
        assert!(error.contains("32 bytes"), "{error}");
    }
}
