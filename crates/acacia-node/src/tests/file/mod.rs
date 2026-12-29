use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;

use uuid::Uuid;

use super::{
    ComponentPayloadError, NODE_FILE_FORMAT, NodeData, NodeFile, NodeHeader, NodeSettings, SerializedReferenceEntry,
    SerializedReferenceTable, UI_DOCUMENT_COMPONENT, try_decode_component_payload,
};

fn entry(type_id: u64, fixed: Vec<u8>) -> SerializedReferenceEntry {
    let mut dynamic = BTreeMap::new();
    dynamic.insert("Zeta".to_string(), vec![9, 8]);
    dynamic.insert("Alpha".to_string(), vec![1, 2, 3]);
    SerializedReferenceEntry::new(type_id, fixed, dynamic).unwrap()
}

#[test]
fn toml_reference_table_round_trips_null_sharing_and_cycle_payloads() {
    let mut refs = SerializedReferenceTable::new();
    let mut first = Vec::new();
    first.extend_from_slice(&2u64.to_le_bytes());
    first.extend_from_slice(&2u64.to_le_bytes());
    first.extend_from_slice(&0u64.to_le_bytes());
    refs.insert(1, entry(u64::MAX, first)).unwrap();
    refs.insert(2, entry(7, 1u64.to_le_bytes().to_vec())).unwrap();

    let encoded = toml::to_string(&refs).unwrap();
    let decoded: SerializedReferenceTable = toml::from_str(&encoded).unwrap();
    assert_eq!(decoded, refs);
    assert!(encoded.find("[1]").unwrap() < encoded.find("[2]").unwrap());
    assert!(encoded.find("Alpha").unwrap() < encoded.find("Zeta").unwrap());
    assert!(encoded.contains(&format!("type_id = {:?}", u64::MAX.to_string())));
}

#[test]
fn toml_reference_table_rejects_noncanonical_or_out_of_range_rids_and_missing_types() {
    for source in [
        "[0]\ntype_id = \"1\"\nfixed = []\n",
        "[01]\ntype_id = \"1\"\nfixed = []\n",
        "[9223372036854775808]\ntype_id = \"1\"\nfixed = []\n",
        "[1]\ntype_id = \"0\"\nfixed = []\n",
    ] {
        assert!(toml::from_str::<SerializedReferenceTable>(source).is_err());
    }
}

#[test]
fn reference_table_accepts_maximum_wire_rid() {
    let mut refs = SerializedReferenceTable::new();
    refs.insert(super::MAX_SERIALIZED_REFERENCE_ID, entry(1, Vec::new()))
        .expect("MAX_SERIALIZED_REFERENCE_ID is within signed 64-bit wire range");

    let encoded = toml::to_string(&refs).unwrap();
    let decoded: SerializedReferenceTable = toml::from_str(&encoded).unwrap();
    assert_eq!(decoded, refs);
}

#[test]
fn node_text_accepts_current_format_and_omits_empty_refs() {
    let node = NodeData {
        id: Uuid::from_u128(2),
        name: "Root".into(),
        order: 0,
        parent: None,
        dimension: Some("general".into()),
        #[cfg(feature = "dimension-3d")]
        transform_3d: None,
        #[cfg(feature = "dimension-2d")]
        transform_2d: None,
        components: acacia_binary::Table::new(),
        scripts: acacia_binary::Table::new(),
        refs: SerializedReferenceTable::new(),
        instance: None,
        overrides: None,
    };
    let file = NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(1),
            name: "format".to_string(),
            format_version: NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![node],
    };
    let encoded = toml::to_string(&file).unwrap();
    assert!(!encoded.contains("refs"));

    let mut unsupported = file;
    unsupported.header.format_version = NODE_FILE_FORMAT + 1;
    assert!(toml::to_string(&unsupported).is_err());
    let unsupported_text = encoded.replace(
        &format!("format_version = {NODE_FILE_FORMAT}"),
        &format!("format_version = {}", unsupported.header.format_version),
    );
    assert!(toml::from_str::<NodeFile>(&unsupported_text).is_err());
}

#[test]
fn node_text_round_trips_an_optional_reference_table() {
    let mut refs = SerializedReferenceTable::new();
    refs.insert(1, entry(9, 0u64.to_le_bytes().to_vec())).unwrap();
    let file = NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(1),
            name: "format refs".to_string(),
            format_version: crate::NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::from_u128(2),
            name: "Root".into(),
            order: 0,
            parent: None,
            dimension: Some("general".into()),
            #[cfg(feature = "dimension-3d")]
            transform_3d: None,
            #[cfg(feature = "dimension-2d")]
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs,
            instance: None,
            overrides: None,
        }],
    };
    let encoded = toml::to_string(&file).unwrap();
    assert!(encoded.contains("[node.refs.1]"));
    assert_eq!(toml::from_str::<NodeFile>(&encoded).unwrap(), file);
}

#[test]
fn component_payload_requires_the_fields_envelope() {
    let descriptor_id = "11111111-0000-0000-0000-000000000001";
    let flat = acacia_binary::Value::Table(acacia_binary::Table::new());
    let error = try_decode_component_payload(descriptor_id, &flat).unwrap_err();
    assert!(matches!(error, ComponentPayloadError::MissingFieldsTable));
    assert_eq!(error.to_string(), "component payload must contain a fields table");
}

#[test]
fn a_general_node_is_the_smallest_authored_node() {
    let id = Uuid::from_u128(7);
    let authored: NodeData =
        toml::from_str(&format!("id = \"{id}\"\nname = \"Root\"\ndimension = \"general\"\n")).unwrap();
    assert_eq!(NodeData::general(id, "Root"), authored);
}

#[test]
fn a_file_is_a_ui_document_when_any_node_carries_the_document_component() {
    let mut file = NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(1),
            name: "menu".to_string(),
            format_version: NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![
            NodeData::general(Uuid::from_u128(2), "template"),
            NodeData::general(Uuid::from_u128(3), "html"),
        ],
    };
    assert!(!file.is_ui_document());

    let empty = || acacia_binary::Value::Table(acacia_binary::Table::new());
    file.nodes[0]
        .components
        .insert("acacia.ui.Element".to_string(), empty());
    assert!(!file.is_ui_document());

    file.nodes[1]
        .components
        .insert(UI_DOCUMENT_COMPONENT.to_string(), empty());
    assert!(file.is_ui_document());
}

#[test]
fn normalize_component_field_value_shortens_f32_and_converts_whole_numbers_to_f32() {
    use crate::normalize_component_field_value;
    use acacia_api_desc::FieldType;
    use acacia_binary::Value;

    assert_eq!(
        normalize_component_field_value(&FieldType::F32, &Value::Float(f64::from(0.3_f32))),
        Value::Float(0.3_f64)
    );
    assert_eq!(
        normalize_component_field_value(&FieldType::F32, &Value::Integer(5)),
        Value::Float(5.0_f64)
    );
    assert_eq!(
        normalize_component_field_value(
            &FieldType::Vec3,
            &Value::Array(vec![
                Value::Integer(1),
                Value::Float(f64::from(0.1_f32)),
                Value::Integer(-2),
            ])
        ),
        Value::Array(vec![Value::Float(1.0), Value::Float(0.1), Value::Float(-2.0)])
    );
    assert_eq!(
        normalize_component_field_value(&FieldType::F64, &Value::Float(0.30000001192092896)),
        Value::Float(0.30000001192092896)
    );
}
