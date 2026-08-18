#[cfg(any(not(feature = "dimension-2d"), not(feature = "dimension-3d")))]
use acacia_ecs::World;
use acacia_node::{binary::read_binary, NODE_FILE_FORMAT};
#[cfg(any(not(feature = "dimension-2d"), not(feature = "dimension-3d")))]
use acacia_node::{load::load_node_file, NodeComponentRegistry, NodeError};
use uuid::Uuid;

const HEADER_SIZE: usize = 40;
const NODE_RECORD_SIZE: usize = 104;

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
    let header_bytes = acacia_binary::binary_value::encode(&acacia_binary::Value::Table(header));

    let name = b"root";
    let name_offset = 0u32;
    let transform_offset = u32::try_from(name.len() + 1).unwrap();
    let dimension_offset = transform_offset + 1;
    let mut strings = Vec::new();
    strings.extend_from_slice(name);
    strings.push(0);
    strings.push(0);
    strings.extend_from_slice(dimension.as_bytes());
    strings.push(0);

    let node_header_offset = HEADER_SIZE + NODE_RECORD_SIZE;
    let reference_data_offset = node_header_offset + header_bytes.len();
    let string_table_offset = reference_data_offset;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"ACND");
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&(string_table_offset as u64).to_le_bytes());
    bytes.extend_from_slice(&(node_header_offset as u64).to_le_bytes());
    bytes.extend_from_slice(&(reference_data_offset as u64).to_le_bytes());

    bytes.extend_from_slice(Uuid::from_u128(2).as_bytes());
    bytes.extend_from_slice(&[0; 16]);
    bytes.extend_from_slice(&name_offset.to_le_bytes());
    bytes.extend_from_slice(&(name.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&0i32.to_le_bytes());
    bytes.extend_from_slice(&transform_offset.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    for _ in 0..6 {
        bytes.extend_from_slice(&0u32.to_le_bytes());
    }
    bytes.extend_from_slice(&dimension_offset.to_le_bytes());
    bytes.extend_from_slice(&(dimension.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.push(0);
    bytes.extend_from_slice(&[0; 3]);
    assert_eq!(bytes.len(), HEADER_SIZE + NODE_RECORD_SIZE);

    bytes.extend_from_slice(&header_bytes);
    bytes.extend_from_slice(&strings);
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
