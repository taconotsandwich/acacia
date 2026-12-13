use std::path::Path;

use crate::field_map::BEHAVIOR_MANIFEST_SCHEMA;

use super::container::MAGIC;
use super::dynamic_field::{dictionary_row, is_null_value, null_value};
use super::{
    AggregateLeaf, DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_BOOL, DYNAMIC_TAG_CHAR, DYNAMIC_TAG_F32, DYNAMIC_TAG_F64,
    DYNAMIC_TAG_I8, DYNAMIC_TAG_I16, DYNAMIC_TAG_I32, DYNAMIC_TAG_QUATERNION, DYNAMIC_TAG_STRING, DYNAMIC_TAG_U16,
    DYNAMIC_TAG_U32, DYNAMIC_TAG_U64, DYNAMIC_TAG_VECTOR2, DYNAMIC_TAG_VECTOR3, DYNAMIC_TAG_VECTOR4,
    DynamicFieldDefault, DynamicFieldEntry, DynamicFieldKind, DynamicReferenceRole, FIELD_MAP_VERSION,
    FIELD_TAG_ASSET_REF, FIELD_TAG_NODE_REF, FIELD_TAG_REFERENCE_RID, FieldBlobEntry, FieldEntry, FieldMapMetadata,
    FieldMapResource, MAX_REFERENCE_RID, ReferenceBinding, ReferenceContract, ReferenceContractId, ReferenceFieldRole,
    ReferenceImplementer, ReferenceTypeEntry, ReplicationPolicy, SerializedTypeOwnerKind, blob_to_value_table,
    dynamic_binary_to_value, dynamic_value_to_binary, load_field_map, load_named_field_map, parse_field_map,
    parse_named_field_map, remap_dynamic_node_refs, try_apply_value_table_to_blob, validate_dynamic_field_payload,
    validate_dynamic_role_payload, value_table_to_blob,
};

const MALFORMED_LAYOUT_FINGERPRINT: u64 = u64::MAX;

#[test]
fn network_schema_is_selected_shape_and_policy_only() {
    let base = crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0x4e37,
        layout_fingerprint: 0,
        blob_size: 4,
        blob_alignment: 4,
        fields: vec![FieldEntry { former_names: Vec::new(),
            replication: ReplicationPolicy::replicated(false, false),
            type_tag: DYNAMIC_TAG_I32,
            ecs_offset: 0,
            name: "Health".into(),
        }],
        dynamic_fields: Vec::new(),
        default_blob: vec![0; 4],
        dynamic_defaults: Vec::new(),
    })
    .unwrap();
    assert_ne!(base.network_schema_id, 0);

    let mut predicted = base.clone();
    predicted.fields[0].replication = ReplicationPolicy::replicated(true, false);
    predicted.layout_fingerprint =
        crate::field_map::reflection::canonical_script_layout_fingerprint(&predicted).unwrap();
    predicted.network_schema_id =
        crate::field_map::reflection::canonical_network_schema_id(&predicted).unwrap();
    assert_eq!(predicted.layout_fingerprint, base.layout_fingerprint);
    assert_ne!(predicted.network_schema_id, base.network_schema_id);

    let mut changed_shape = base.clone();
    changed_shape.fields[0].type_tag = DYNAMIC_TAG_U32;
    changed_shape.layout_fingerprint =
        crate::field_map::reflection::canonical_script_layout_fingerprint(&changed_shape).unwrap();
    changed_shape.network_schema_id =
        crate::field_map::reflection::canonical_network_schema_id(&changed_shape).unwrap();
    assert_ne!(changed_shape.layout_fingerprint, base.layout_fingerprint);
    assert_ne!(changed_shape.network_schema_id, base.network_schema_id);

    let mut unrelated_shape = base.clone();
    unrelated_shape.blob_size = 8;
    unrelated_shape.fields.push(FieldEntry { former_names: Vec::new(),
        replication: ReplicationPolicy::NONE,
        type_tag: DYNAMIC_TAG_I32,
        ecs_offset: 4,
        name: "LocalOnly".into(),
    });
    unrelated_shape.default_blob.resize(8, 0);
    unrelated_shape.layout_fingerprint =
        crate::field_map::reflection::canonical_script_layout_fingerprint(&unrelated_shape).unwrap();
    unrelated_shape.network_schema_id =
        crate::field_map::reflection::canonical_network_schema_id(&unrelated_shape).unwrap();
    assert_ne!(unrelated_shape.layout_fingerprint, base.layout_fingerprint);
    assert_eq!(unrelated_shape.network_schema_id, base.network_schema_id);
}

#[test]
fn network_schema_matches_weaver_for_dynamic_aggregate_reference_contract() {
    let owner_type_id = 0x4e37;
    let mut entry = FieldBlobEntry {
        network_schema_id: 0,
        type_id: owner_type_id,
        layout_fingerprint: 0,
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![DynamicFieldEntry { former_names: Vec::new(),
            kind: DynamicFieldKind::Array,
            replication: ReplicationPolicy::replicated(true, false),
            element_tag: DYNAMIC_TAG_AGGREGATE,
            key_tag: 0,
            value_tag: 0,
            name: "Values".into(),
            element_layout: vec![
                AggregateLeaf {
                    path: "Nested.Count".into(),
                    tag: DYNAMIC_TAG_I32,
                    former_names: Vec::new(),
                },
                AggregateLeaf {
                    path: "Nested.Payload".into(),
                    tag: FIELD_TAG_REFERENCE_RID,
                    former_names: Vec::new(),
                },
            ],
            key_layout: Vec::new(),
            value_layout: Vec::new(),
        }],
        default_blob: Vec::new(),
        dynamic_defaults: Vec::new(),
    };
    let contracts = vec![ReferenceContract {
        declared_type: "Contracts.IPayload".into(),
        implementers: vec![ReferenceImplementer {
            full_name: "Metadata.Payload".into(),
            type_id: xxhash_rust::xxh64::xxh64(b"Metadata.Payload", 0),
        }],
    }];
    let bindings = vec![ReferenceBinding {
        owner_kind: SerializedTypeOwnerKind::Script,
        owner_type_id,
        field_name: "Values".into(),
        role: ReferenceFieldRole::Dynamic {
            role: DynamicReferenceRole::Element,
            aggregate_path: Some("Nested.Payload".into()),
        },
        contract_id: ReferenceContractId(0),
    }];

    let network_schema_id =
        super::reflection::canonical_network_schema_id_with_contracts(&entry, &contracts, &bindings).unwrap();
    assert_eq!(network_schema_id, 0x2691_abe5_6951_89be);
    entry.layout_fingerprint = super::reflection::canonical_script_layout_fingerprint(&entry).unwrap();
    entry.network_schema_id = network_schema_id;
    let resource = FieldMapResource::from_metadata(FieldMapMetadata {
        script_types: vec![entry.clone()],
        reference_types: Vec::new(),
        reference_contracts: contracts,
        reference_bindings: bindings,
    });
    assert_eq!(resource.script_packet_metadata_build_count(), 1);
    assert_eq!(
        resource.script_packet_layout_id(owner_type_id).unwrap(),
        entry.layout_fingerprint
    );
    assert_eq!(
        resource.script_network_schema_id(owner_type_id).unwrap(),
        network_schema_id
    );
}

#[test]
fn script_packet_layout_and_field_metadata_are_built_once_and_reused() {
    let entry = crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0x1234,
        layout_fingerprint: 0,
        blob_size: 4,
        blob_alignment: 4,
        fields: vec![FieldEntry { former_names: Vec::new(),
            replication: Default::default(),
            type_tag: DYNAMIC_TAG_I32,
            ecs_offset: 0,
            name: "Value".to_owned(),
        }],
        dynamic_fields: vec![],
        default_blob: vec![0; 4],
        dynamic_defaults: vec![],
    })
    .expect("seal canonical v1 field-map fixture");
    let resource = FieldMapResource::from_entries(vec![entry]);
    assert_eq!(resource.script_packet_metadata_build_count(), 1);
    let layout = resource.script_packet_layout_id(0x1234).unwrap();
    let fields = resource.script_packet_field_ids(0x1234).unwrap();
    let fields_pointer = std::ptr::from_ref(fields);
    for _ in 0..1_024 {
        assert_eq!(resource.script_packet_layout_id(0x1234).unwrap(), layout);
        assert_eq!(
            std::ptr::from_ref(resource.script_packet_field_ids(0x1234).unwrap()),
            fields_pointer
        );
    }
    assert_eq!(resource.script_packet_metadata_build_count(), 1);
}

fn build_field_map_bin(entries: &[FieldBlobEntry]) -> Vec<u8> {
    let mut data = Vec::new();
    data.extend_from_slice(MAGIC);
    data.extend_from_slice(&FIELD_MAP_VERSION.to_le_bytes());
    data.extend_from_slice(&0u16.to_le_bytes());
    data.extend_from_slice(&(entries.len() as u16).to_le_bytes());

    for entry in entries {
        data.extend_from_slice(&entry.type_id.to_le_bytes());
        assert_ne!(entry.layout_fingerprint, 0);
        data.extend_from_slice(&entry.layout_fingerprint.to_le_bytes());
        data.extend_from_slice(&entry.network_schema_id.to_le_bytes());
        data.extend_from_slice(&entry.blob_size.to_le_bytes());
        data.extend_from_slice(&entry.blob_alignment.to_le_bytes());
        data.extend_from_slice(&(entry.fields.len() as u16).to_le_bytes());

        for field in &entry.fields {
            data.push(field.type_tag);
            data.push(field.replication.wire_bits());
            data.extend_from_slice(&u16::MAX.to_le_bytes());
            data.extend_from_slice(&field.ecs_offset.to_le_bytes());
            write_test_string(&mut data, &field.name);
            write_test_strings(&mut data, &field.former_names);
        }

        data.extend_from_slice(&(entry.dynamic_fields.len() as u16).to_le_bytes());
        for field in &entry.dynamic_fields {
            data.push(field.kind as u8);
            data.push(field.element_tag);
            data.push(field.key_tag);
            data.push(field.value_tag);
            data.push(field.replication.wire_bits());
            data.extend_from_slice(&u16::MAX.to_le_bytes());
            write_test_string(&mut data, &field.name);
            write_test_strings(&mut data, &field.former_names);
            write_layout(&mut data, &field.element_layout);
            write_layout(&mut data, &field.key_layout);
            write_layout(&mut data, &field.value_layout);
        }

        let mut defaults = serde_json::Map::new();
        for (name, value) in blob_to_value_table(&entry.default_blob, &entry.fields) {
            defaults.insert(name, serde_json::to_value(value).unwrap());
        }
        for field in &entry.dynamic_fields {
            let value = if let Some(default) = entry
                .dynamic_defaults
                .iter()
                .find(|default| default.name == field.name)
            {
                let value = dynamic_binary_to_value(&default.bytes, field).unwrap();
                if is_null_value(&value) {
                    serde_json::Value::Null
                } else {
                    serde_json::to_value(value).unwrap()
                }
            } else {
                match field.kind {
                    DynamicFieldKind::Dictionary => serde_json::Value::Null,
                    DynamicFieldKind::Scalar if field.value_tag == DYNAMIC_TAG_CHAR => {
                        serde_json::json!(65)
                    }
                    _ => panic!("missing encoded default for woven field {}", field.name),
                }
            };
            defaults.insert(field.name.clone(), value);
        }
        let defaults = serde_json::to_vec(&defaults).unwrap();
        data.extend_from_slice(&(defaults.len() as u32).to_le_bytes());
        data.extend_from_slice(&defaults);
    }

    data.extend_from_slice(&0u16.to_le_bytes());

    data
}

fn replace_single_entry_defaults(mut data: Vec<u8>, json: &str) -> Vec<u8> {
    let defaults_start = data
        .iter()
        .rposition(|byte| *byte == b'{')
        .expect("defaults object");
    data.truncate(defaults_start - 4);
    data.extend_from_slice(&(json.len() as u32).to_le_bytes());
    data.extend_from_slice(json.as_bytes());
    data.extend_from_slice(&0u16.to_le_bytes());
    data
}

fn build_single_dynamic_field_map(
    field: &DynamicFieldEntry,
    default: serde_json::Value,
) -> Vec<u8> {
    let mut entry = FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xD1A6,
        layout_fingerprint: 0,
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![field.clone()],
        default_blob: Vec::new(),
        dynamic_defaults: Vec::new(),
    };
    let layout_fingerprint = crate::field_map::reflection::canonical_script_layout_fingerprint(&entry)
        .unwrap_or(MALFORMED_LAYOUT_FINGERPRINT);
    entry.layout_fingerprint = layout_fingerprint;
    let network_schema_id =
        crate::field_map::reflection::canonical_network_schema_id(&entry).unwrap_or(u64::MAX - 1);
    let mut data = Vec::new();
    data.extend_from_slice(MAGIC);
    data.extend_from_slice(&FIELD_MAP_VERSION.to_le_bytes());
    data.extend_from_slice(&0u16.to_le_bytes());
    data.extend_from_slice(&1u16.to_le_bytes());
    data.extend_from_slice(&0xD1A6u64.to_le_bytes());
    data.extend_from_slice(&layout_fingerprint.to_le_bytes());
    data.extend_from_slice(&network_schema_id.to_le_bytes());
    data.extend_from_slice(&0u32.to_le_bytes());
    data.extend_from_slice(&1u32.to_le_bytes());
    data.extend_from_slice(&0u16.to_le_bytes());
    data.extend_from_slice(&1u16.to_le_bytes());
    data.push(field.kind as u8);
    data.push(field.element_tag);
    data.push(field.key_tag);
    data.push(field.value_tag);
    data.push(field.replication.wire_bits());
    data.extend_from_slice(&u16::MAX.to_le_bytes());
    write_test_string(&mut data, &field.name);
    write_test_strings(&mut data, &field.former_names);
    write_layout(&mut data, &field.element_layout);
    write_layout(&mut data, &field.key_layout);
    write_layout(&mut data, &field.value_layout);

    let mut defaults = serde_json::Map::new();
    defaults.insert(field.name.clone(), default);
    let defaults = serde_json::to_vec(&defaults).unwrap();
    data.extend_from_slice(&(defaults.len() as u32).to_le_bytes());
    data.extend_from_slice(&defaults);
    data.extend_from_slice(&0u16.to_le_bytes());
    data
}

fn write_layout(data: &mut Vec<u8>, layout: &[AggregateLeaf]) {
    data.extend_from_slice(&(layout.len() as u16).to_le_bytes());
    for leaf in layout {
        data.push(leaf.tag);
        data.extend_from_slice(&u16::MAX.to_le_bytes());
        data.extend_from_slice(&(leaf.path.len() as u16).to_le_bytes());
        data.extend_from_slice(leaf.path.as_bytes());
        write_test_strings(data, &leaf.former_names);
    }
}

fn write_test_string(data: &mut Vec<u8>, value: &str) {
    data.extend_from_slice(&(value.len() as u16).to_le_bytes());
    data.extend_from_slice(value.as_bytes());
}

fn write_test_strings(data: &mut Vec<u8>, values: &[String]) {
    data.extend_from_slice(&(values.len() as u16).to_le_bytes());
    for value in values {
        write_test_string(data, value);
    }
}

fn build_reference_field_map_bin() -> Vec<u8> {
    build_named_reference_field_map_bin("Game.IAbility", "Game.FireAbility")
}

/// The reference fixture with its contract and its one implementer renamed.
fn build_named_reference_field_map_bin(declared_type: &str, implementer_name: &str) -> Vec<u8> {
    let implementer_id = xxhash_rust::xxh64::xxh64(implementer_name.as_bytes(), 0);
    let script_entry = crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0x51,
        layout_fingerprint: 0,
        blob_size: 8,
        blob_alignment: 8,
        fields: vec![FieldEntry { former_names: Vec::new(),
            replication: Default::default(),
            type_tag: FIELD_TAG_REFERENCE_RID,
            ecs_offset: 0,
            name: "Ability".into(),
        }],
        dynamic_fields: vec![
            DynamicFieldEntry { former_names: Vec::new(),
                replication: Default::default(),
                kind: DynamicFieldKind::List,
                element_tag: FIELD_TAG_REFERENCE_RID,
                key_tag: 0,
                value_tag: 0,
                name: "Abilities".into(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            },
            DynamicFieldEntry { former_names: Vec::new(),
                replication: Default::default(),
                kind: DynamicFieldKind::Dictionary,
                element_tag: 0,
                key_tag: DYNAMIC_TAG_I32,
                value_tag: FIELD_TAG_REFERENCE_RID,
                name: "Lookup".into(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            },
            DynamicFieldEntry { former_names: Vec::new(),
                replication: Default::default(),
                kind: DynamicFieldKind::List,
                element_tag: DYNAMIC_TAG_AGGREGATE,
                key_tag: 0,
                value_tag: 0,
                name: "Nested".into(),
                element_layout: vec![AggregateLeaf {
                    path: "Ability".into(),
                    tag: FIELD_TAG_REFERENCE_RID,
                    former_names: Vec::new(),
                }],
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            },
        ],
        default_blob: vec![0; 8],
        dynamic_defaults: Vec::new(),
    })
    .expect("seal reference fixture script layout");
    let reference_entry = ReferenceTypeEntry {
        full_name: implementer_name.into(),
        factory_eligible: true,
        field_blob: FieldBlobEntry {
            network_schema_id: 0,
            type_id: implementer_id,
            layout_fingerprint: 0,
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry { former_names: Vec::new(),
                replication: Default::default(),
                type_tag: DYNAMIC_TAG_I32,
                ecs_offset: 0,
                name: "Power".into(),
            }],
            dynamic_fields: Vec::new(),
            default_blob: vec![0; 4],
            dynamic_defaults: Vec::new(),
        },
    };
    let contract = ReferenceContract {
        declared_type: declared_type.into(),
        implementers: vec![ReferenceImplementer {
            full_name: implementer_name.into(),
            type_id: implementer_id,
        }],
    };
    let bindings = vec![
        ReferenceBinding {
            owner_kind: SerializedTypeOwnerKind::Script,
            owner_type_id: 0x51,
            field_name: "Ability".into(),
            role: ReferenceFieldRole::Fixed,
            contract_id: ReferenceContractId(0),
        },
        ReferenceBinding {
            owner_kind: SerializedTypeOwnerKind::Script,
            owner_type_id: 0x51,
            field_name: "Abilities".into(),
            role: ReferenceFieldRole::Dynamic {
                role: DynamicReferenceRole::Element,
                aggregate_path: None,
            },
            contract_id: ReferenceContractId(0),
        },
        ReferenceBinding {
            owner_kind: SerializedTypeOwnerKind::Script,
            owner_type_id: 0x51,
            field_name: "Lookup".into(),
            role: ReferenceFieldRole::Dynamic {
                role: DynamicReferenceRole::Value,
                aggregate_path: None,
            },
            contract_id: ReferenceContractId(0),
        },
        ReferenceBinding {
            owner_kind: SerializedTypeOwnerKind::Script,
            owner_type_id: 0x51,
            field_name: "Nested".into(),
            role: ReferenceFieldRole::Dynamic {
                role: DynamicReferenceRole::Element,
                aggregate_path: Some("Ability".into()),
            },
            contract_id: ReferenceContractId(0),
        },
    ];
    let resource = FieldMapResource::from_metadata(super::FieldMapMetadata {
        script_types: vec![script_entry.clone()],
        reference_types: vec![reference_entry],
        reference_contracts: vec![contract],
        reference_bindings: bindings,
    });
    let reference_type = resource.reference_type_by_id(implementer_id).unwrap();
    let (reference_layout_id, _) =
        crate::reference_table::fingerprints::reference_layout_fingerprint(&resource, reference_type)
            .expect("compute reference fixture layout");
    let mut data = Vec::new();
    data.extend_from_slice(MAGIC);
    data.extend_from_slice(&FIELD_MAP_VERSION.to_le_bytes());
    data.extend_from_slice(&1u16.to_le_bytes());
    write_test_string(&mut data, declared_type);
    data.extend_from_slice(&1u16.to_le_bytes());
    write_test_string(&mut data, implementer_name);
    data.extend_from_slice(&implementer_id.to_le_bytes());

    data.extend_from_slice(&1u16.to_le_bytes());
    data.extend_from_slice(&0x51u64.to_le_bytes());
    data.extend_from_slice(&script_entry.layout_fingerprint.to_le_bytes());
    data.extend_from_slice(&script_entry.network_schema_id.to_le_bytes());
    data.extend_from_slice(&8u32.to_le_bytes());
    data.extend_from_slice(&8u32.to_le_bytes());
    data.extend_from_slice(&1u16.to_le_bytes());
    data.push(FIELD_TAG_REFERENCE_RID);
    data.push(0);
    data.extend_from_slice(&0u16.to_le_bytes());
    data.extend_from_slice(&0u16.to_le_bytes());
    write_test_string(&mut data, "Ability");
    data.extend_from_slice(&0u16.to_le_bytes());

    data.extend_from_slice(&3u16.to_le_bytes());
    data.extend_from_slice(&[DynamicFieldKind::List as u8, FIELD_TAG_REFERENCE_RID, 0, 0]);
    data.push(0);
    data.extend_from_slice(&0u16.to_le_bytes());
    write_test_string(&mut data, "Abilities");
    data.extend_from_slice(&0u16.to_le_bytes());
    data.extend_from_slice(&0u16.to_le_bytes());
    data.extend_from_slice(&0u16.to_le_bytes());
    data.extend_from_slice(&0u16.to_le_bytes());

    data.extend_from_slice(&[
        DynamicFieldKind::Dictionary as u8,
        0,
        DYNAMIC_TAG_I32,
        FIELD_TAG_REFERENCE_RID,
    ]);
    data.push(0);
    data.extend_from_slice(&0u16.to_le_bytes());
    write_test_string(&mut data, "Lookup");
    data.extend_from_slice(&0u16.to_le_bytes());
    data.extend_from_slice(&0u16.to_le_bytes());
    data.extend_from_slice(&0u16.to_le_bytes());
    data.extend_from_slice(&0u16.to_le_bytes());

    data.extend_from_slice(&[DynamicFieldKind::List as u8, DYNAMIC_TAG_AGGREGATE, 0, 0]);
    data.push(0);
    data.extend_from_slice(&u16::MAX.to_le_bytes());
    write_test_string(&mut data, "Nested");
    data.extend_from_slice(&0u16.to_le_bytes());
    data.extend_from_slice(&1u16.to_le_bytes());
    data.push(FIELD_TAG_REFERENCE_RID);
    data.extend_from_slice(&0u16.to_le_bytes());
    write_test_string(&mut data, "Ability");
    data.extend_from_slice(&0u16.to_le_bytes());
    data.extend_from_slice(&0u16.to_le_bytes());
    data.extend_from_slice(&0u16.to_le_bytes());

    let defaults = br#"{"Ability":null,"Abilities":null,"Lookup":null,"Nested":null}"#;
    data.extend_from_slice(&(defaults.len() as u32).to_le_bytes());
    data.extend_from_slice(defaults);

    data.extend_from_slice(&1u16.to_le_bytes());
    write_test_string(&mut data, implementer_name);
    data.push(1);
    data.extend_from_slice(&implementer_id.to_le_bytes());
    data.extend_from_slice(&reference_layout_id.get().to_le_bytes());
    data.extend_from_slice(&0u64.to_le_bytes());
    data.extend_from_slice(&4u32.to_le_bytes());
    data.extend_from_slice(&4u32.to_le_bytes());
    data.extend_from_slice(&1u16.to_le_bytes());
    data.push(DYNAMIC_TAG_I32);
    data.push(0);
    data.extend_from_slice(&u16::MAX.to_le_bytes());
    data.extend_from_slice(&0u16.to_le_bytes());
    write_test_string(&mut data, "Power");
    data.extend_from_slice(&0u16.to_le_bytes());
    data.extend_from_slice(&0u16.to_le_bytes());
    let reference_defaults = br#"{"Power":0}"#;
    data.extend_from_slice(&(reference_defaults.len() as u32).to_le_bytes());
    data.extend_from_slice(reference_defaults);
    data
}

#[test]
fn interpolation_policy_accepts_only_fixed_float_vector_and_quaternion_fields() {
    let mut entry = FieldBlobEntry {
        network_schema_id: 0,
        type_id: 1,
        layout_fingerprint: 0,
        blob_size: 16,
        blob_alignment: 4,
        fields: vec![FieldEntry { former_names: Vec::new(),
            replication: ReplicationPolicy::replicated(true, true),
            type_tag: DYNAMIC_TAG_F32,
            ecs_offset: 0,
            name: "Position".into(),
        }],
        dynamic_fields: Vec::new(),
        default_blob: vec![0; 16],
        dynamic_defaults: Vec::new(),
    };
    for tag in 0..=20 {
        entry.fields[0].type_tag = tag;
        let result = crate::field_map::reflection::canonical_network_schema_id(&entry);
        assert_eq!(result.is_ok(), matches!(tag, 0 | 3 | 8..=11), "tag {tag}");
    }
    entry.fields[0].type_tag = DYNAMIC_TAG_F32;
    let interpolated = crate::field_map::reflection::canonical_network_schema_id(&entry).unwrap();
    entry.fields[0].replication.interpolate = false;
    assert_ne!(
        interpolated,
        crate::field_map::reflection::canonical_network_schema_id(&entry).unwrap()
    );
    entry.fields.clear();
    entry.dynamic_fields.push(DynamicFieldEntry { former_names: Vec::new(),
        kind: DynamicFieldKind::Array,
        replication: ReplicationPolicy::replicated(false, true),
        element_tag: DYNAMIC_TAG_F32,
        key_tag: 0,
        value_tag: 0,
        name: "Positions".into(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    });
    assert!(crate::field_map::reflection::canonical_network_schema_id(&entry).is_err());
}

#[test]
fn replace_script_reference_fields_populates_and_replaces_registry_entries() {
    use crate::{
        ScriptReferenceField, ScriptReferenceFieldRegistry, ScriptReferenceFieldShape,
        ScriptReferenceValueShape,
    };

    let old_id = xxhash_rust::xxh64::xxh64(b"Game.OldScript", 0);
    let old_entry = crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: old_id,
        layout_fingerprint: 0,
        blob_size: 16,
        blob_alignment: 1,
        fields: vec![FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: FIELD_TAG_NODE_REF,
            ecs_offset: 0,
            name: "Legacy".to_owned(),
        }],
        dynamic_fields: Vec::new(),
        default_blob: vec![0; 16],
        dynamic_defaults: Vec::new(),
    })
    .unwrap();
    let mut previous = FieldMapResource::from_entries(vec![old_entry]);
    previous.register_name("Game.OldScript".to_owned(), old_id);

    let next_id = xxhash_rust::xxh64::xxh64(b"Game.NextScript", 0);
    let next_entry = crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: next_id,
        layout_fingerprint: 0,
        blob_size: 16,
        blob_alignment: 1,
        fields: vec![FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: FIELD_TAG_NODE_REF,
            ecs_offset: 0,
            name: "Target".to_owned(),
        }],
        dynamic_fields: vec![
            DynamicFieldEntry {
                former_names: Vec::new(),
                replication: Default::default(),
                kind: DynamicFieldKind::List,
                element_tag: FIELD_TAG_NODE_REF,
                key_tag: 0,
                value_tag: 0,
                name: "Targets".to_owned(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            },
            DynamicFieldEntry {
                former_names: Vec::new(),
                replication: Default::default(),
                kind: DynamicFieldKind::Dictionary,
                element_tag: 0,
                key_tag: DYNAMIC_TAG_STRING,
                value_tag: DYNAMIC_TAG_AGGREGATE,
                name: "Nested".to_owned(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: vec![AggregateLeaf {
                    path: "Node".to_owned(),
                    tag: FIELD_TAG_NODE_REF,
                    former_names: Vec::new(),
                }],
            },
        ],
        default_blob: vec![0; 16],
        dynamic_defaults: Vec::new(),
    })
    .unwrap();
    let mut next = FieldMapResource::from_entries(vec![next_entry]);
    next.register_name("Game.NextScript".to_owned(), next_id);

    let mut registry = ScriptReferenceFieldRegistry::new();
    super::reflection::replace_script_reference_fields(&mut registry, None, &previous).unwrap();
    assert!(registry.contains_script("Game.OldScript"));
    assert_eq!(
        registry.fields("Game.OldScript"),
        Some([ScriptReferenceField::direct("Legacy")].as_slice())
    );

    super::reflection::replace_script_reference_fields(&mut registry, Some(&previous), &next)
        .unwrap();
    assert!(!registry.contains_script("Game.OldScript"));
    assert_eq!(
        registry.fields("Game.NextScript"),
        Some(
            [
                ScriptReferenceField::direct("Target"),
                ScriptReferenceField {
                    name: "Targets".to_owned(),
                    shape: ScriptReferenceFieldShape::Sequence(ScriptReferenceValueShape::Direct),
                },
                ScriptReferenceField {
                    name: "Nested".to_owned(),
                    shape: ScriptReferenceFieldShape::Dictionary {
                        key: None,
                        value: Some(ScriptReferenceValueShape::Nested(vec!["Node".to_owned()])),
                    },
                },
            ]
            .as_slice()
        )
    );
}

#[test]
fn dynamic_field_entry_contains_reference_rid_covers_every_kind_and_role() {
    let make = |kind, element_tag, key_tag, value_tag, element_layout, key_layout, value_layout| {
        DynamicFieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            kind,
            element_tag,
            key_tag,
            value_tag,
            name: "Field".to_owned(),
            element_layout,
            key_layout,
            value_layout,
        }
    };
    let leaf = |tag| {
        vec![AggregateLeaf {
            path: "Item".to_owned(),
            tag,
            former_names: Vec::new(),
        }]
    };

    assert!(!make(
        DynamicFieldKind::Scalar,
        0,
        0,
        DYNAMIC_TAG_I32,
        vec![],
        vec![],
        vec![]
    )
    .contains_reference_rid());
    assert!(make(
        DynamicFieldKind::Scalar,
        0,
        0,
        FIELD_TAG_REFERENCE_RID,
        vec![],
        vec![],
        vec![]
    )
    .contains_reference_rid());
    assert!(!make(
        DynamicFieldKind::Scalar,
        0,
        0,
        DYNAMIC_TAG_AGGREGATE,
        vec![],
        vec![],
        leaf(DYNAMIC_TAG_I32)
    )
    .contains_reference_rid());
    assert!(make(
        DynamicFieldKind::Scalar,
        0,
        0,
        DYNAMIC_TAG_AGGREGATE,
        vec![],
        vec![],
        leaf(FIELD_TAG_REFERENCE_RID)
    )
    .contains_reference_rid());

    assert!(!make(
        DynamicFieldKind::List,
        DYNAMIC_TAG_I32,
        0,
        0,
        vec![],
        vec![],
        vec![]
    )
    .contains_reference_rid());
    assert!(make(
        DynamicFieldKind::List,
        FIELD_TAG_REFERENCE_RID,
        0,
        0,
        vec![],
        vec![],
        vec![]
    )
    .contains_reference_rid());
    assert!(!make(
        DynamicFieldKind::Array,
        DYNAMIC_TAG_AGGREGATE,
        0,
        0,
        leaf(DYNAMIC_TAG_I32),
        vec![],
        vec![]
    )
    .contains_reference_rid());
    assert!(make(
        DynamicFieldKind::Set,
        DYNAMIC_TAG_AGGREGATE,
        0,
        0,
        leaf(FIELD_TAG_REFERENCE_RID),
        vec![],
        vec![]
    )
    .contains_reference_rid());

    assert!(!make(
        DynamicFieldKind::Dictionary,
        0,
        DYNAMIC_TAG_I32,
        DYNAMIC_TAG_I32,
        vec![],
        vec![],
        vec![]
    )
    .contains_reference_rid());
    assert!(make(
        DynamicFieldKind::Dictionary,
        0,
        DYNAMIC_TAG_I32,
        FIELD_TAG_REFERENCE_RID,
        vec![],
        vec![],
        vec![]
    )
    .contains_reference_rid());
    assert!(!make(
        DynamicFieldKind::Dictionary,
        0,
        DYNAMIC_TAG_I32,
        DYNAMIC_TAG_AGGREGATE,
        vec![],
        vec![],
        leaf(DYNAMIC_TAG_I32)
    )
    .contains_reference_rid());
    assert!(make(
        DynamicFieldKind::Dictionary,
        0,
        DYNAMIC_TAG_I32,
        DYNAMIC_TAG_AGGREGATE,
        vec![],
        vec![],
        leaf(FIELD_TAG_REFERENCE_RID)
    )
    .contains_reference_rid());
}

#[test]
fn parse_validates_two_implementers_and_layout_and_schema_fingerprints() {
    let make_ref_entry = |name: &str| {
        let type_id = xxhash_rust::xxh64::xxh64(name.as_bytes(), 0);
        ReferenceTypeEntry {
            full_name: name.into(),
            factory_eligible: true,
            field_blob: FieldBlobEntry {
                network_schema_id: 0,
                type_id,
                layout_fingerprint: 0,
                blob_size: 4,
                blob_alignment: 4,
                fields: vec![FieldEntry {
                    former_names: Vec::new(),
                    replication: Default::default(),
                    type_tag: DYNAMIC_TAG_I32,
                    ecs_offset: 0,
                    name: "Power".into(),
                }],
                dynamic_fields: Vec::new(),
                default_blob: vec![0; 4],
                dynamic_defaults: Vec::new(),
            },
        }
    };
    let ref_alpha = make_ref_entry("Game.Alpha");
    let ref_beta = make_ref_entry("Game.Beta");
    let script_entry = crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0x51,
        layout_fingerprint: 0,
        blob_size: 8,
        blob_alignment: 8,
        fields: vec![FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: FIELD_TAG_REFERENCE_RID,
            ecs_offset: 0,
            name: "Ability".into(),
        }],
        dynamic_fields: Vec::new(),
        default_blob: vec![0; 8],
        dynamic_defaults: Vec::new(),
    })
    .unwrap();
    let bindings = vec![ReferenceBinding {
        owner_kind: SerializedTypeOwnerKind::Script,
        owner_type_id: 0x51,
        field_name: "Ability".into(),
        role: ReferenceFieldRole::Fixed,
        contract_id: ReferenceContractId(0),
    }];
    let contract = ReferenceContract {
        declared_type: "Game.IAbility".into(),
        implementers: vec![
            ReferenceImplementer {
                full_name: "Game.Alpha".into(),
                type_id: ref_alpha.field_blob.type_id,
            },
            ReferenceImplementer {
                full_name: "Game.Beta".into(),
                type_id: ref_beta.field_blob.type_id,
            },
        ],
    };
    let resource = FieldMapResource::from_metadata(FieldMapMetadata {
        script_types: vec![script_entry.clone()],
        reference_types: vec![ref_alpha.clone(), ref_beta.clone()],
        reference_contracts: vec![contract],
        reference_bindings: bindings,
    });
    let alpha_layout_id = crate::reference_table::fingerprints::reference_layout_fingerprint(
        &resource,
        resource.reference_type_by_id(ref_alpha.field_blob.type_id).unwrap(),
    )
    .unwrap()
    .0
    .get();
    let beta_layout_id = crate::reference_table::fingerprints::reference_layout_fingerprint(
        &resource,
        resource.reference_type_by_id(ref_beta.field_blob.type_id).unwrap(),
    )
    .unwrap()
    .0
    .get();

    let build = |contract_names: [&str; 2],
                 ref_names: [&str; 2],
                 script_layout_xor: u64,
                 script_schema_xor: u64,
                 first_ref_layout_xor: u64| {
        let mut data = Vec::new();
        data.extend_from_slice(MAGIC);
        data.extend_from_slice(&FIELD_MAP_VERSION.to_le_bytes());
        data.extend_from_slice(&1u16.to_le_bytes());
        write_test_string(&mut data, "Game.IAbility");
        data.extend_from_slice(&2u16.to_le_bytes());
        for name in contract_names {
            write_test_string(&mut data, name);
            let id = xxhash_rust::xxh64::xxh64(name.as_bytes(), 0);
            data.extend_from_slice(&id.to_le_bytes());
        }

        data.extend_from_slice(&1u16.to_le_bytes());
        data.extend_from_slice(&0x51u64.to_le_bytes());
        data.extend_from_slice(&(script_entry.layout_fingerprint ^ script_layout_xor).to_le_bytes());
        data.extend_from_slice(&(script_entry.network_schema_id ^ script_schema_xor).to_le_bytes());
        data.extend_from_slice(&8u32.to_le_bytes());
        data.extend_from_slice(&8u32.to_le_bytes());
        data.extend_from_slice(&1u16.to_le_bytes());
        data.push(FIELD_TAG_REFERENCE_RID);
        data.push(0);
        data.extend_from_slice(&0u16.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        write_test_string(&mut data, "Ability");
        data.extend_from_slice(&0u16.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        let script_defaults = br#"{"Ability":null}"#;
        data.extend_from_slice(&(script_defaults.len() as u32).to_le_bytes());
        data.extend_from_slice(script_defaults);

        data.extend_from_slice(&2u16.to_le_bytes());
        for (index, name) in ref_names.into_iter().enumerate() {
            let id = xxhash_rust::xxh64::xxh64(name.as_bytes(), 0);
            let mut layout_id = if name == "Game.Alpha" {
                alpha_layout_id
            } else {
                beta_layout_id
            };
            if index == 0 {
                layout_id ^= first_ref_layout_xor;
            }
            write_test_string(&mut data, name);
            data.push(1);
            data.extend_from_slice(&id.to_le_bytes());
            data.extend_from_slice(&layout_id.to_le_bytes());
            data.extend_from_slice(&0u64.to_le_bytes());
            data.extend_from_slice(&4u32.to_le_bytes());
            data.extend_from_slice(&4u32.to_le_bytes());
            data.extend_from_slice(&1u16.to_le_bytes());
            data.push(DYNAMIC_TAG_I32);
            data.push(0);
            data.extend_from_slice(&u16::MAX.to_le_bytes());
            data.extend_from_slice(&0u16.to_le_bytes());
            write_test_string(&mut data, "Power");
            data.extend_from_slice(&0u16.to_le_bytes());
            data.extend_from_slice(&0u16.to_le_bytes());
            let ref_defaults = br#"{"Power":0}"#;
            data.extend_from_slice(&(ref_defaults.len() as u32).to_le_bytes());
            data.extend_from_slice(ref_defaults);
        }
        data
    };

    let valid = parse_field_map(&build(["Game.Alpha", "Game.Beta"], ["Game.Alpha", "Game.Beta"], 0, 0, 0))
        .expect("sorted multi-implementer field map should parse");
    assert_eq!(valid.reference_contracts[0].implementers.len(), 2);
    assert_eq!(
        valid
            .reference_types
            .iter()
            .map(|entry| entry.full_name.as_str())
            .collect::<Vec<_>>(),
        vec!["Game.Alpha", "Game.Beta"]
    );

    assert!(
        parse_field_map(&build(["Game.Beta", "Game.Alpha"], ["Game.Alpha", "Game.Beta"], 0, 0, 0))
            .unwrap_err()
            .to_string()
            .contains("implementers must be in strict ordinal fullName order")
    );
    assert!(
        parse_field_map(&build(["Game.Alpha", "Game.Beta"], ["Game.Beta", "Game.Alpha"], 0, 0, 0))
            .unwrap_err()
            .to_string()
            .contains("reference types must be in strict ordinal fullName order")
    );
    assert!(
        parse_field_map(&build(["Game.Alpha", "Game.Beta"], ["Game.Alpha", "Game.Beta"], 1, 0, 0))
            .unwrap_err()
            .to_string()
            .contains("ships layout fingerprint")
    );
    assert!(
        parse_field_map(&build(["Game.Alpha", "Game.Beta"], ["Game.Alpha", "Game.Beta"], 0, 1, 0))
            .unwrap_err()
            .to_string()
            .contains("ships network schema ID")
    );
    assert!(
        parse_field_map(&build(["Game.Alpha", "Game.Beta"], ["Game.Alpha", "Game.Beta"], 0, 0, 1))
            .unwrap_err()
            .to_string()
            .contains("ships layout fingerprint")
    );
}

#[test]
fn parse_validates_reference_defaults_across_multiple_scripts_and_dynamic_aggregates() {
    let helper_script = crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0x52,
        layout_fingerprint: 0,
        blob_size: 4,
        blob_alignment: 4,
        fields: vec![FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: DYNAMIC_TAG_I32,
            ecs_offset: 0,
            name: "Health".into(),
        }],
        dynamic_fields: Vec::new(),
        default_blob: vec![10, 0, 0, 0],
        dynamic_defaults: Vec::new(),
    })
    .unwrap();
    let template = build_reference_field_map_bin();
    let ref_defaults_marker = br#"{"Ability":null,"Abilities":null,"Lookup":null,"Nested":null}"#;
    let first_defaults_pos = template
        .windows(ref_defaults_marker.len())
        .position(|window| window == ref_defaults_marker)
        .expect("script 0x51 defaults");
    let after_first_script = first_defaults_pos + ref_defaults_marker.len();
    let script_count_pos = template
        .windows(8)
        .position(|window| window == 0x51u64.to_le_bytes())
        .expect("script 0x51 type id")
        - 2;

    let build_with_first_defaults = |first_defaults: &[u8]| {
        let mut data = Vec::new();
        data.extend_from_slice(&template[..script_count_pos]);
        data.extend_from_slice(&2u16.to_le_bytes());
        data.extend_from_slice(&template[script_count_pos + 2..first_defaults_pos - 4]);
        data.extend_from_slice(&(first_defaults.len() as u32).to_le_bytes());
        data.extend_from_slice(first_defaults);

        data.extend_from_slice(&helper_script.type_id.to_le_bytes());
        data.extend_from_slice(&helper_script.layout_fingerprint.to_le_bytes());
        data.extend_from_slice(&helper_script.network_schema_id.to_le_bytes());
        data.extend_from_slice(&4u32.to_le_bytes());
        data.extend_from_slice(&4u32.to_le_bytes());
        data.extend_from_slice(&1u16.to_le_bytes());
        data.push(DYNAMIC_TAG_I32);
        data.push(0);
        data.extend_from_slice(&u16::MAX.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        write_test_string(&mut data, "Health");
        data.extend_from_slice(&0u16.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        let helper_defaults = br#"{"Health":10}"#;
        data.extend_from_slice(&(helper_defaults.len() as u32).to_le_bytes());
        data.extend_from_slice(helper_defaults);

        data.extend_from_slice(&template[after_first_script..]);
        data
    };

    let valid = parse_field_map(&build_with_first_defaults(
        br#"{"Ability":null,"Abilities":null,"Lookup":null,"Nested":[{"Ability":null},{"Ability":0}]}"#,
    ))
    .expect("two-script map with canonical aggregate reference defaults should parse");
    assert_eq!(valid.script_types.len(), 2);

    assert!(parse_field_map(&build_with_first_defaults(
        br#"{"Ability":null,"Abilities":[1],"Lookup":null,"Nested":null}"#,
    ))
    .unwrap_err()
    .to_string()
    .contains("reference collection Abilities must be null"));

    assert!(parse_field_map(&build_with_first_defaults(
        br#"{"Ability":null,"Abilities":null,"Lookup":null,"Nested":[{"Ability":1}]}"#,
    ))
    .unwrap_err()
    .to_string()
    .contains("reference leaf Nested.Ability must be null or RID zero"));
}

#[test]
fn field_map_resource_queries_named_types_network_schema_packet_fields_and_extension() {
    use std::collections::BTreeMap;

    let metadata = parse_field_map(&build_reference_field_map_bin()).unwrap();
    let implementer_id = xxhash_rust::xxh64::xxh64(b"Game.FireAbility", 0);
    let mut resource = FieldMapResource::from_metadata(metadata);
    resource.register_name("Game.AbilityUser".to_owned(), 0x51);

    let named = resource
        .named_script_types()
        .map(|(name, entry)| (name.to_owned(), entry.type_id))
        .collect::<BTreeMap<_, _>>();
    assert_eq!(named, BTreeMap::from([("Game.AbilityUser".to_owned(), 0x51)]));

    let script_entry = resource.get_by_id(0x51).unwrap().clone();
    assert_eq!(
        resource.network_schema_for_fields(&script_entry),
        Ok(script_entry.network_schema_id)
    );

    let packet_ids = resource.reference_packet_field_ids(implementer_id).unwrap();
    assert_eq!(packet_ids.id_for_name("Power"), Some(1));
    assert_eq!(packet_ids.len(), 1);
    assert!(resource.reference_packet_field_ids(0x9999).is_err());

    let extra_id = xxhash_rust::xxh64::xxh64(b"Game.Extra", 0);
    let extra_entry = crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: extra_id,
        layout_fingerprint: 0,
        blob_size: 4,
        blob_alignment: 4,
        fields: vec![FieldEntry {
            former_names: Vec::new(),
            replication: ReplicationPolicy::replicated(false, false),
            type_tag: DYNAMIC_TAG_I32,
            ecs_offset: 0,
            name: "Charges".into(),
        }],
        dynamic_fields: Vec::new(),
        default_blob: vec![0; 4],
        dynamic_defaults: Vec::new(),
    })
    .unwrap();
    let computed_schema = resource.network_schema_for_fields(&extra_entry).unwrap();
    assert_ne!(computed_schema, 0);
    assert_ne!(computed_schema, 1);
    assert_eq!(computed_schema, extra_entry.network_schema_id);
    let extended = resource.with_script_types([extra_entry]).unwrap();
    assert_eq!(extended.script_types().count(), 2);
    assert!(extended.get_by_id(0x51).is_some());
    assert!(extended.get_by_id(extra_id).is_some());
    assert!(extended.reference_type_by_id(implementer_id).is_some());
    assert_eq!(extended.reference_contracts().len(), 1);
    assert_eq!(extended.reference_bindings().len(), 4);
}
