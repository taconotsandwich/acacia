#[cfg(any(not(feature = "dimension-2d"), not(feature = "dimension-3d")))]
use acacia_ecs::World;
use acacia_node::{
    NODE_FILE_FORMAT,
    binary::{
        read_binary,
        test_layout::{BASE_NODE_RECORD_SIZE, ENTRY_SIZE, HEADER_SIZE},
    },
};
#[cfg(any(not(feature = "dimension-2d"), not(feature = "dimension-3d")))]
use acacia_node::{NodeComponentRegistry, NodeError, load::load_node_file};
use uuid::Uuid;

/// One transformless node with an authored dimension, hand-assembled so the
/// boundary is tested against the format itself rather than the writer. Its
/// field mask is empty: the parent, transform, order, instance, overrides and
/// reference slots all take the reader's constants, and the dimension and the
/// transform kind come from the header defaults. That leaves the narrowest
/// record the format can emit.
fn packed_transformless_node(dimension: &str) -> Vec<u8> {
    let mut header = acacia_binary::Table::new();
    header.insert(
        "id".to_owned(),
        acacia_binary::Value::String(Uuid::from_u128(1).to_string()),
    );
    header.insert(
        "name".to_owned(),
        acacia_binary::Value::String("dimension-boundary".to_owned()),
    );
    header.insert(
        "format_version".to_owned(),
        acacia_binary::Value::Integer(i64::from(NODE_FILE_FORMAT)),
    );
    let encoded_header =
        acacia_binary::binary_value::encode(&acacia_binary::Value::Table(header)).unwrap();
    assert_eq!(&encoded_header[..6], b"AVAL\x01\x00");
    let header_bytes = &encoded_header[6..];

    let name_entry = 0u32;
    let dimension_entry = 1u32;
    let node_header_entry = 2u32;
    let payloads = [b"root".as_slice(), dimension.as_bytes(), header_bytes];
    let mut entry_data = Vec::new();
    let mut entry_offsets = vec![0u32];
    for payload in payloads {
        entry_data.extend_from_slice(payload);
        entry_offsets.push(u32::try_from(entry_data.len()).unwrap());
    }
    let entry_count = u32::try_from(entry_offsets.len() - 1).unwrap();
    let entry_table_offset = HEADER_SIZE + BASE_NODE_RECORD_SIZE;
    let data_offset = entry_table_offset + entry_offsets.len() * ENTRY_SIZE;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"ACND");
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&entry_count.to_le_bytes());
    bytes.extend_from_slice(&node_header_entry.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&dimension_entry.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&u32::try_from(entry_table_offset).unwrap().to_le_bytes());
    assert_eq!(bytes.len(), HEADER_SIZE);

    bytes.extend_from_slice(Uuid::from_u128(2).as_bytes());
    bytes.extend_from_slice(&name_entry.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    assert_eq!(bytes.len(), HEADER_SIZE + BASE_NODE_RECORD_SIZE);

    for offset in entry_offsets {
        bytes.extend_from_slice(&offset.to_le_bytes());
    }
    assert_eq!(bytes.len(), data_offset);
    bytes.extend_from_slice(&entry_data);
    bytes
}

#[cfg(not(feature = "dimension-2d"))]
#[test]
fn packed_2d_dimension_is_a_hard_error_when_2d_is_disabled() {
    let file = read_binary(&packed_transformless_node("2d")).unwrap();
    let error =
        load_node_file(&mut World::new(), &NodeComponentRegistry::new(), &file).unwrap_err();
    assert!(matches!(
        error,
        NodeError::UnavailableDimension {
            dimension: "2d",
            ..
        }
    ));
}

#[cfg(not(feature = "dimension-3d"))]
#[test]
fn packed_3d_dimension_is_a_hard_error_when_3d_is_disabled() {
    let file = read_binary(&packed_transformless_node("3d")).unwrap();
    let error =
        load_node_file(&mut World::new(), &NodeComponentRegistry::new(), &file).unwrap_err();
    assert!(matches!(
        error,
        NodeError::UnavailableDimension {
            dimension: "3d",
            ..
        }
    ));
}

#[cfg(feature = "dimension-2d")]
#[test]
fn packed_transformless_2d_dimension_loads_when_2d_is_selected() {
    let file = read_binary(&packed_transformless_node("2d")).unwrap();
    assert_eq!(file.nodes[0].dimension.as_deref(), Some("2d"));
}

#[cfg(feature = "dimension-3d")]
#[test]
fn packed_transformless_3d_dimension_loads_when_3d_is_selected() {
    let file = read_binary(&packed_transformless_node("3d")).unwrap();
    assert_eq!(file.nodes[0].dimension.as_deref(), Some("3d"));
}
