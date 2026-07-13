use std::path::Path;

use super::container::MAGIC;
use super::dynamic_field::{dictionary_row, is_null_toml_value, null_toml_value};
use super::{
    blob_to_toml, dynamic_binary_to_toml, dynamic_toml_to_binary, load_field_map,
    load_named_field_map, parse_field_map, parse_named_field_map, remap_dynamic_node_refs,
    toml_to_blob, try_apply_toml_to_blob, validate_dynamic_field_payload,
    validate_dynamic_role_payload, AggregateLeaf, DynamicFieldDefault, DynamicFieldEntry,
    DynamicFieldKind, DynamicReferenceRole, FieldBlobEntry, FieldEntry, FieldMapMetadata,
    FieldMapResource, ReferenceBinding, ReferenceContract, ReferenceContractId, ReferenceFieldRole,
    ReferenceImplementer, ReferenceTypeEntry, ReplicationPolicy, SerializedTypeOwnerKind,
    DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_BOOL, DYNAMIC_TAG_CHAR, DYNAMIC_TAG_F32, DYNAMIC_TAG_I16,
    DYNAMIC_TAG_I32, DYNAMIC_TAG_I8, DYNAMIC_TAG_QUATERNION, DYNAMIC_TAG_STRING, DYNAMIC_TAG_U16,
    DYNAMIC_TAG_U32, DYNAMIC_TAG_U64, DYNAMIC_TAG_VECTOR2, DYNAMIC_TAG_VECTOR3,
    DYNAMIC_TAG_VECTOR4, FIELD_TAG_ASSET_REF, FIELD_TAG_NODE_REF, FIELD_TAG_REFERENCE_RID,
    MAX_REFERENCE_RID, VERSION,
};

const MALFORMED_LAYOUT_FINGERPRINT: u64 = u64::MAX;

#[test]
fn network_schema_is_selected_shape_and_policy_only() {
    let base = crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0x4e37,
        layout_fingerprint: 0,
        type_aliases: Vec::new(),
        blob_size: 4,
        blob_alignment: 4,
        fields: vec![FieldEntry {
            replication: ReplicationPolicy::replicated(false),
            type_tag: DYNAMIC_TAG_I32,
            ecs_offset: 0,
            name: "Health".into(),
            aliases: Vec::new(),
        }],
        dynamic_fields: Vec::new(),
        default_blob: vec![0; 4],
        dynamic_defaults: Vec::new(),
    })
    .unwrap();
    assert_ne!(base.network_schema_id, 0);

    let mut predicted = base.clone();
    predicted.fields[0].replication = ReplicationPolicy::replicated(true);
    predicted.layout_fingerprint =
        crate::field_map::canonical_script_layout_fingerprint(&predicted).unwrap();
    predicted.network_schema_id =
        crate::field_map::canonical_network_schema_id(&predicted).unwrap();
    assert_eq!(predicted.layout_fingerprint, base.layout_fingerprint);
    assert_ne!(predicted.network_schema_id, base.network_schema_id);

    let mut changed_shape = base.clone();
    changed_shape.fields[0].type_tag = DYNAMIC_TAG_U32;
    changed_shape.layout_fingerprint =
        crate::field_map::canonical_script_layout_fingerprint(&changed_shape).unwrap();
    changed_shape.network_schema_id =
        crate::field_map::canonical_network_schema_id(&changed_shape).unwrap();
    assert_ne!(changed_shape.layout_fingerprint, base.layout_fingerprint);
    assert_ne!(changed_shape.network_schema_id, base.network_schema_id);

    let mut unrelated_shape = base.clone();
    unrelated_shape.blob_size = 8;
    unrelated_shape.fields.push(FieldEntry {
        replication: ReplicationPolicy::NONE,
        type_tag: DYNAMIC_TAG_I32,
        ecs_offset: 4,
        name: "LocalOnly".into(),
        aliases: Vec::new(),
    });
    unrelated_shape.default_blob.resize(8, 0);
    unrelated_shape.layout_fingerprint =
        crate::field_map::canonical_script_layout_fingerprint(&unrelated_shape).unwrap();
    unrelated_shape.network_schema_id =
        crate::field_map::canonical_network_schema_id(&unrelated_shape).unwrap();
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
        type_aliases: Vec::new(),
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![DynamicFieldEntry {
            kind: DynamicFieldKind::Array,
            replication: ReplicationPolicy::replicated(true),
            element_tag: DYNAMIC_TAG_AGGREGATE,
            key_tag: 0,
            value_tag: 0,
            name: "Values".into(),
            aliases: Vec::new(),
            element_layout: vec![
                AggregateLeaf {
                    path: "Nested.Count".into(),
                    tag: DYNAMIC_TAG_I32,
                    aliases: Vec::new(),
                },
                AggregateLeaf {
                    path: "Nested.Payload".into(),
                    tag: FIELD_TAG_REFERENCE_RID,
                    aliases: Vec::new(),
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
        super::canonical_network_schema_id_with_contracts(&entry, &contracts, &bindings).unwrap();
    assert_eq!(network_schema_id, 0x9c5f_2deb_d10c_7ba7);
    entry.layout_fingerprint = super::canonical_script_layout_fingerprint(&entry).unwrap();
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
    let entry = crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0x1234,
        layout_fingerprint: 0,
        type_aliases: vec![0x5678],
        blob_size: 4,
        blob_alignment: 4,
        fields: vec![FieldEntry {
            replication: Default::default(),
            type_tag: DYNAMIC_TAG_I32,
            ecs_offset: 0,
            name: "Value".to_owned(),
            aliases: vec!["LegacyValue".to_owned()],
        }],
        dynamic_fields: vec![],
        default_blob: vec![0; 4],
        dynamic_defaults: vec![],
    })
    .expect("seal canonical v8 field-map fixture");
    let resource = FieldMapResource::from_entries(vec![entry]);
    assert_eq!(resource.script_packet_metadata_build_count(), 1);
    let layout = resource.script_packet_layout_id(0x1234).unwrap();
    let fields = resource.script_packet_field_ids(0x1234).unwrap();
    let fields_pointer = std::ptr::from_ref(fields);
    for _ in 0..1_024 {
        assert_eq!(resource.script_packet_layout_id(0x5678).unwrap(), layout);
        assert_eq!(
            std::ptr::from_ref(resource.script_packet_field_ids(0x5678).unwrap()),
            fields_pointer
        );
    }
    assert_eq!(resource.script_packet_metadata_build_count(), 1);
}

fn build_field_map_bin(entries: &[FieldBlobEntry]) -> Vec<u8> {
    let mut data = Vec::new();
    data.extend_from_slice(MAGIC);
    data.extend_from_slice(&VERSION.to_le_bytes());
    data.extend_from_slice(&0u16.to_le_bytes());
    data.extend_from_slice(&(entries.len() as u16).to_le_bytes());

    for entry in entries {
        data.extend_from_slice(&entry.type_id.to_le_bytes());
        assert_ne!(entry.layout_fingerprint, 0);
        data.extend_from_slice(&entry.layout_fingerprint.to_le_bytes());
        data.extend_from_slice(&entry.network_schema_id.to_le_bytes());
        data.extend_from_slice(&(entry.type_aliases.len() as u16).to_le_bytes());
        for alias in &entry.type_aliases {
            data.extend_from_slice(&alias.to_le_bytes());
        }
        data.extend_from_slice(&entry.blob_size.to_le_bytes());
        data.extend_from_slice(&entry.blob_alignment.to_le_bytes());
        data.extend_from_slice(&(entry.fields.len() as u16).to_le_bytes());

        for field in &entry.fields {
            data.push(field.type_tag);
            data.push(field.replication.wire_bits());
            data.extend_from_slice(&u16::MAX.to_le_bytes());
            data.extend_from_slice(&field.ecs_offset.to_le_bytes());
            let name_bytes = field.name.as_bytes();
            data.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            data.extend_from_slice(name_bytes);
            write_aliases(&mut data, &field.aliases);
        }

        data.extend_from_slice(&(entry.dynamic_fields.len() as u16).to_le_bytes());
        for field in &entry.dynamic_fields {
            data.push(field.kind as u8);
            data.push(field.element_tag);
            data.push(field.key_tag);
            data.push(field.value_tag);
            data.push(field.replication.wire_bits());
            data.extend_from_slice(&u16::MAX.to_le_bytes());
            let name_bytes = field.name.as_bytes();
            data.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            data.extend_from_slice(name_bytes);
            write_aliases(&mut data, &field.aliases);
            write_layout(&mut data, &field.element_layout);
            write_layout(&mut data, &field.key_layout);
            write_layout(&mut data, &field.value_layout);
        }

        let mut defaults = serde_json::Map::new();
        for (name, value) in blob_to_toml(&entry.default_blob, &entry.fields) {
            defaults.insert(name, serde_json::to_value(value).unwrap());
        }
        for field in &entry.dynamic_fields {
            let value = if let Some(default) = entry
                .dynamic_defaults
                .iter()
                .find(|default| default.name == field.name)
            {
                let value = dynamic_binary_to_toml(&default.bytes, field).unwrap();
                if is_null_toml_value(&value) {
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
        type_aliases: Vec::new(),
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![field.clone()],
        default_blob: Vec::new(),
        dynamic_defaults: Vec::new(),
    };
    let layout_fingerprint = crate::field_map::canonical_script_layout_fingerprint(&entry)
        .unwrap_or(MALFORMED_LAYOUT_FINGERPRINT);
    entry.layout_fingerprint = layout_fingerprint;
    let network_schema_id =
        crate::field_map::canonical_network_schema_id(&entry).unwrap_or(u64::MAX - 1);
    let mut data = Vec::new();
    data.extend_from_slice(MAGIC);
    data.extend_from_slice(&VERSION.to_le_bytes());
    data.extend_from_slice(&0u16.to_le_bytes());
    data.extend_from_slice(&1u16.to_le_bytes());
    data.extend_from_slice(&0xD1A6u64.to_le_bytes());
    data.extend_from_slice(&layout_fingerprint.to_le_bytes());
    data.extend_from_slice(&network_schema_id.to_le_bytes());
    data.extend_from_slice(&0u16.to_le_bytes());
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
    data.extend_from_slice(&(field.name.len() as u16).to_le_bytes());
    data.extend_from_slice(field.name.as_bytes());
    write_aliases(&mut data, &field.aliases);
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
        write_aliases(data, &leaf.aliases);
    }
}

fn write_aliases(data: &mut Vec<u8>, aliases: &[String]) {
    data.extend_from_slice(&(aliases.len() as u16).to_le_bytes());
    for alias in aliases {
        data.extend_from_slice(&(alias.len() as u16).to_le_bytes());
        data.extend_from_slice(alias.as_bytes());
    }
}

fn write_test_string(data: &mut Vec<u8>, value: &str) {
    data.extend_from_slice(&(value.len() as u16).to_le_bytes());
    data.extend_from_slice(value.as_bytes());
}

fn build_reference_field_map_bin() -> Vec<u8> {
    let implementer_name = "Game.FireAbility";
    let implementer_id = xxhash_rust::xxh64::xxh64(implementer_name.as_bytes(), 0);
    let script_entry = crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0x51,
        layout_fingerprint: 0,
        type_aliases: Vec::new(),
        blob_size: 8,
        blob_alignment: 8,
        fields: vec![FieldEntry {
            replication: Default::default(),
            type_tag: FIELD_TAG_REFERENCE_RID,
            ecs_offset: 0,
            name: "Ability".into(),
            aliases: Vec::new(),
        }],
        dynamic_fields: vec![
            DynamicFieldEntry {
                replication: Default::default(),
                kind: DynamicFieldKind::List,
                element_tag: FIELD_TAG_REFERENCE_RID,
                key_tag: 0,
                value_tag: 0,
                name: "Abilities".into(),
                aliases: Vec::new(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            },
            DynamicFieldEntry {
                replication: Default::default(),
                kind: DynamicFieldKind::Dictionary,
                element_tag: 0,
                key_tag: DYNAMIC_TAG_I32,
                value_tag: FIELD_TAG_REFERENCE_RID,
                name: "Lookup".into(),
                aliases: Vec::new(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            },
            DynamicFieldEntry {
                replication: Default::default(),
                kind: DynamicFieldKind::List,
                element_tag: DYNAMIC_TAG_AGGREGATE,
                key_tag: 0,
                value_tag: 0,
                name: "Nested".into(),
                aliases: Vec::new(),
                element_layout: vec![AggregateLeaf {
                    path: "Ability".into(),
                    tag: FIELD_TAG_REFERENCE_RID,
                    aliases: Vec::new(),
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
            type_aliases: vec![xxhash_rust::xxh64::xxh64(b"Game.LegacyFireAbility", 0)],
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                replication: Default::default(),
                type_tag: DYNAMIC_TAG_I32,
                ecs_offset: 0,
                name: "Power".into(),
                aliases: Vec::new(),
            }],
            dynamic_fields: Vec::new(),
            default_blob: vec![0; 4],
            dynamic_defaults: Vec::new(),
        },
    };
    let contract = ReferenceContract {
        declared_type: "Game.IAbility".into(),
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
        crate::reference_table::reference_layout_fingerprint(&resource, reference_type)
            .expect("compute reference fixture layout");
    let mut data = Vec::new();
    data.extend_from_slice(MAGIC);
    data.extend_from_slice(&VERSION.to_le_bytes());
    data.extend_from_slice(&1u16.to_le_bytes());
    write_test_string(&mut data, "Game.IAbility");
    data.extend_from_slice(&1u16.to_le_bytes());
    write_test_string(&mut data, implementer_name);
    data.extend_from_slice(&implementer_id.to_le_bytes());

    data.extend_from_slice(&1u16.to_le_bytes());
    data.extend_from_slice(&0x51u64.to_le_bytes());
    data.extend_from_slice(&script_entry.layout_fingerprint.to_le_bytes());
    data.extend_from_slice(&script_entry.network_schema_id.to_le_bytes());
    data.extend_from_slice(&0u16.to_le_bytes());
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
    data.extend_from_slice(&1u16.to_le_bytes());
    data.extend_from_slice(&xxhash_rust::xxh64::xxh64(b"Game.LegacyFireAbility", 0).to_le_bytes());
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
fn reference_reload_requires_the_exact_active_schema() {
    let metadata = parse_field_map(&build_reference_field_map_bin()).unwrap();
    let active = FieldMapResource::from_metadata(metadata.clone());
    let exact = FieldMapResource::from_metadata(metadata.clone());
    assert!(active
        .validate_reference_reload_compatibility(&exact)
        .is_ok());

    let mut changed_metadata = metadata;
    changed_metadata.reference_types[0].field_blob.fields[0].name = "Force".to_owned();
    changed_metadata.reference_types[0]
        .field_blob
        .layout_fingerprint = 0;
    let changed_metadata =
        crate::field_map::seal_field_map_metadata_layout_fingerprints(changed_metadata)
            .expect("seal changed reference schema");
    let changed = FieldMapResource::from_metadata(changed_metadata);
    let error = active
        .validate_reference_reload_compatibility(&changed)
        .unwrap_err();
    assert!(error.contains("changed its woven layout fingerprint"));
}

#[test]
fn parse_empty_field_map() {
    let data = build_field_map_bin(&[]);
    let entries = parse_field_map(&data).unwrap();
    assert!(entries.script_types.is_empty());
}

#[test]
fn field_map_v8_parses_normalized_reference_contracts_types_and_role_bindings() {
    let metadata = parse_field_map(&build_reference_field_map_bin()).unwrap();
    assert_eq!(metadata.script_types.len(), 1);
    assert_eq!(metadata.reference_types.len(), 1);
    assert_eq!(metadata.reference_contracts.len(), 1);
    assert_eq!(metadata.reference_bindings.len(), 4);
    assert_eq!(
        metadata.reference_contracts[0].declared_type,
        "Game.IAbility"
    );
    assert_eq!(
        metadata.reference_contracts[0].implementers[0].full_name,
        "Game.FireAbility"
    );
    assert_eq!(metadata.script_types[0].default_blob, 0u64.to_le_bytes());
    assert!(metadata.reference_bindings.iter().any(|binding| {
        binding.owner_kind == SerializedTypeOwnerKind::Script
            && binding.field_name == "Ability"
            && binding.role == ReferenceFieldRole::Fixed
    }));
    assert!(metadata.reference_bindings.iter().any(|binding| {
        binding.field_name == "Abilities"
            && binding.role
                == (ReferenceFieldRole::Dynamic {
                    role: DynamicReferenceRole::Element,
                    aggregate_path: None,
                })
    }));
    assert!(metadata.reference_bindings.iter().any(|binding| {
        binding.field_name == "Lookup"
            && binding.role
                == (ReferenceFieldRole::Dynamic {
                    role: DynamicReferenceRole::Value,
                    aggregate_path: None,
                })
    }));
    assert!(metadata.reference_bindings.iter().any(|binding| {
        binding.field_name == "Nested"
            && binding.role
                == (ReferenceFieldRole::Dynamic {
                    role: DynamicReferenceRole::Element,
                    aggregate_path: Some("Ability".into()),
                })
    }));

    let resource = super::FieldMapResource::from_metadata(metadata);
    let reference_type = resource.reference_type_by_name("Game.FireAbility").unwrap();
    assert!(reference_type.factory_eligible);
    assert_eq!(reference_type.field_blob.default_blob, 0i32.to_le_bytes());
    assert_eq!(
        resource
            .reference_type_by_name("Game.LegacyFireAbility")
            .unwrap()
            .full_name,
        "Game.FireAbility"
    );
    assert_eq!(
        resource
            .fixed_reference_contract(SerializedTypeOwnerKind::Script, 0x51, "Ability")
            .unwrap()
            .declared_type,
        "Game.IAbility"
    );
}

#[test]
fn reference_rid_fixed_and_dynamic_wires_are_u64_le_bounded_by_i64_max() {
    assert_eq!(super::element_fixed_size(FIELD_TAG_REFERENCE_RID), Some(8));
    let field = FieldEntry {
        replication: Default::default(),
        type_tag: FIELD_TAG_REFERENCE_RID,
        ecs_offset: 0,
        name: "Ability".into(),
        aliases: vec![],
    };
    let mut table = toml::Table::new();
    table.insert(
        "Ability".into(),
        toml::Value::Integer(MAX_REFERENCE_RID as i64),
    );
    let blob = toml_to_blob(&table, std::slice::from_ref(&field), 8);
    assert_eq!(blob, MAX_REFERENCE_RID.to_le_bytes());
    assert_eq!(
        blob_to_toml(&blob, &[field])["Ability"].as_integer(),
        Some(i64::MAX)
    );

    let dynamic = DynamicFieldEntry {
        replication: Default::default(),
        kind: DynamicFieldKind::List,
        element_tag: FIELD_TAG_REFERENCE_RID,
        key_tag: 0,
        value_tag: 0,
        name: "Abilities".into(),
        aliases: vec![],
        element_layout: vec![],
        key_layout: vec![],
        value_layout: vec![],
    };
    let value = toml::Value::Array(vec![
        toml::Value::Integer(0),
        toml::Value::Integer(i64::MAX),
    ]);
    let bytes = dynamic_toml_to_binary(&value, &dynamic).unwrap();
    assert!(validate_dynamic_field_payload(&bytes, &dynamic));
    assert_eq!(
        dynamic_binary_to_toml(&bytes, &dynamic),
        Some(value.clone())
    );

    let mut invalid = 1i32.to_le_bytes().to_vec();
    invalid.extend_from_slice(&(MAX_REFERENCE_RID + 1).to_le_bytes());
    assert!(!validate_dynamic_field_payload(&invalid, &dynamic));
    assert!(super::validate_standalone(
        FIELD_TAG_REFERENCE_RID,
        &(MAX_REFERENCE_RID + 1).to_le_bytes(),
        false,
    )
    .is_err());
    assert!(super::array_insert_element(
        &0i32.to_le_bytes(),
        FIELD_TAG_REFERENCE_RID,
        0,
        &(MAX_REFERENCE_RID + 1).to_le_bytes(),
    )
    .is_none());
    assert!(dynamic_toml_to_binary(
        &toml::Value::Array(vec![toml::Value::Integer(-1)]),
        &dynamic
    )
    .is_none());

    let set = DynamicFieldEntry {
        replication: Default::default(),
        kind: DynamicFieldKind::Set,
        name: "UniqueAbilities".into(),
        ..dynamic.clone()
    };
    let set_bytes = dynamic_toml_to_binary(&value, &set).unwrap();
    assert!(validate_dynamic_field_payload(&set_bytes, &set));
    assert_eq!(
        dynamic_binary_to_toml(&set_bytes, &set),
        Some(value.clone())
    );

    let dictionary = DynamicFieldEntry {
        replication: Default::default(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_I32,
        value_tag: FIELD_TAG_REFERENCE_RID,
        name: "NamedAbilities".into(),
        aliases: vec![],
        element_layout: vec![],
        key_layout: vec![],
        value_layout: vec![],
    };
    let rows = toml::Value::Array(vec![dictionary_row(
        toml::Value::Integer(7),
        toml::Value::Integer(i64::MAX),
    )]);
    let dictionary_bytes = dynamic_toml_to_binary(&rows, &dictionary).unwrap();
    assert!(validate_dynamic_field_payload(
        &dictionary_bytes,
        &dictionary
    ));
    assert_eq!(
        dynamic_binary_to_toml(&dictionary_bytes, &dictionary),
        Some(rows)
    );
}

#[test]
fn field_map_v8_rejects_v7_without_a_compatibility_path() {
    let mut data = build_field_map_bin(&[]);
    data[4..6].copy_from_slice(&7u16.to_le_bytes());
    assert!(parse_field_map(&data)
        .unwrap_err()
        .to_string()
        .contains("unsupported field_map version: 7"));
}

#[test]
fn field_map_v8_rejects_rid_roles_without_a_contract() {
    let entry = crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0x20,
        layout_fingerprint: 0,
        type_aliases: vec![],
        blob_size: 8,
        blob_alignment: 8,
        fields: vec![FieldEntry {
            replication: Default::default(),
            type_tag: FIELD_TAG_REFERENCE_RID,
            ecs_offset: 0,
            name: "Ability".into(),
            aliases: vec![],
        }],
        dynamic_fields: vec![],
        default_blob: vec![0; 8],
        dynamic_defaults: vec![],
    })
    .expect("seal canonical v8 field-map fixture");
    assert!(parse_field_map(&build_field_map_bin(&[entry]))
        .unwrap_err()
        .to_string()
        .contains("requires a reference contract"));
}

fn fixed_layout_entry(
    fields: Vec<FieldEntry>,
    blob_size: u32,
    blob_alignment: u32,
) -> FieldBlobEntry {
    FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xF1ED,
        layout_fingerprint: MALFORMED_LAYOUT_FINGERPRINT,
        type_aliases: vec![],
        blob_size,
        blob_alignment,
        fields,
        dynamic_fields: vec![],
        default_blob: vec![0; blob_size as usize],
        dynamic_defaults: vec![],
    }
}

fn fixed_field(name: &str, type_tag: u8, ecs_offset: u16) -> FieldEntry {
    FieldEntry {
        replication: Default::default(),
        type_tag,
        ecs_offset,
        name: name.into(),
        aliases: vec![],
    }
}

#[test]
fn field_map_v8_rejects_invalid_fixed_layout_offsets_and_bounds() {
    let non_monotonic = fixed_layout_entry(
        vec![
            fixed_field("Enabled", DYNAMIC_TAG_BOOL, 0),
            fixed_field("Count", DYNAMIC_TAG_I32, 4),
            fixed_field("Short", DYNAMIC_TAG_I16, 2),
        ],
        8,
        4,
    );
    assert!(parse_field_map(&build_field_map_bin(&[non_monotonic]))
        .unwrap_err()
        .to_string()
        .contains("non-monotonic offset"));

    let overlap = fixed_layout_entry(
        vec![
            fixed_field("Count", DYNAMIC_TAG_I32, 0),
            fixed_field("Short", DYNAMIC_TAG_I16, 2),
        ],
        4,
        4,
    );
    assert!(parse_field_map(&build_field_map_bin(&[overlap]))
        .unwrap_err()
        .to_string()
        .contains("overlaps the previous field"));

    let misaligned = fixed_layout_entry(
        vec![
            fixed_field("Enabled", DYNAMIC_TAG_BOOL, 0),
            fixed_field("Count", DYNAMIC_TAG_I32, 2),
        ],
        8,
        4,
    );
    assert!(parse_field_map(&build_field_map_bin(&[misaligned]))
        .unwrap_err()
        .to_string()
        .contains("is not aligned to 4"));

    let out_of_bounds =
        fixed_layout_entry(vec![fixed_field("Identifier", DYNAMIC_TAG_U64, 0)], 4, 8);
    assert!(parse_field_map(&build_field_map_bin(&[out_of_bounds]))
        .unwrap_err()
        .to_string()
        .contains("beyond blob size 4"));
}

#[test]
fn field_map_v8_rejects_unsupported_fixed_tags_and_invalid_blob_geometry() {
    let unsupported = fixed_layout_entry(vec![fixed_field("Text", DYNAMIC_TAG_STRING, 0)], 4, 1);
    assert!(parse_field_map(&build_field_map_bin(&[unsupported]))
        .unwrap_err()
        .to_string()
        .contains("unsupported type tag 13"));

    let insufficient_alignment =
        fixed_layout_entry(vec![fixed_field("Identifier", DYNAMIC_TAG_U64, 0)], 8, 4);
    assert!(
        parse_field_map(&build_field_map_bin(&[insufficient_alignment]))
            .unwrap_err()
            .to_string()
            .contains("less than required fixed layout alignment 8")
    );

    let partially_aligned_tail =
        fixed_layout_entry(vec![fixed_field("Count", DYNAMIC_TAG_I32, 0)], 6, 4);
    assert!(
        parse_field_map(&build_field_map_bin(&[partially_aligned_tail]))
            .unwrap_err()
            .to_string()
            .contains("blob size 6 is not a multiple of blob alignment 4")
    );
}

#[test]
fn field_map_v8_rejects_unsorted_and_unused_reference_contracts() {
    let mut unsorted = Vec::new();
    unsorted.extend_from_slice(MAGIC);
    unsorted.extend_from_slice(&VERSION.to_le_bytes());
    unsorted.extend_from_slice(&2u16.to_le_bytes());
    write_test_string(&mut unsorted, "Game.ZContract");
    unsorted.extend_from_slice(&0u16.to_le_bytes());
    write_test_string(&mut unsorted, "Game.AContract");
    unsorted.extend_from_slice(&0u16.to_le_bytes());
    unsorted.extend_from_slice(&0u16.to_le_bytes());
    unsorted.extend_from_slice(&0u16.to_le_bytes());
    assert!(parse_field_map(&unsorted)
        .unwrap_err()
        .to_string()
        .contains("strict ordinal declaredType order"));

    let implementer_name = "Game.FireAbility";
    let implementer_id = xxhash_rust::xxh64::xxh64(implementer_name.as_bytes(), 0);
    let mut unused = Vec::new();
    unused.extend_from_slice(MAGIC);
    unused.extend_from_slice(&VERSION.to_le_bytes());
    unused.extend_from_slice(&1u16.to_le_bytes());
    write_test_string(&mut unused, "Game.IAbility");
    unused.extend_from_slice(&1u16.to_le_bytes());
    write_test_string(&mut unused, implementer_name);
    unused.extend_from_slice(&implementer_id.to_le_bytes());
    unused.extend_from_slice(&0u16.to_le_bytes());
    unused.extend_from_slice(&1u16.to_le_bytes());
    write_test_string(&mut unused, implementer_name);
    unused.push(1);
    unused.extend_from_slice(&implementer_id.to_le_bytes());
    unused.extend_from_slice(&MALFORMED_LAYOUT_FINGERPRINT.to_le_bytes());
    unused.extend_from_slice(&0u64.to_le_bytes());
    unused.extend_from_slice(&0u16.to_le_bytes());
    unused.extend_from_slice(&0u32.to_le_bytes());
    unused.extend_from_slice(&1u32.to_le_bytes());
    unused.extend_from_slice(&0u16.to_le_bytes());
    unused.extend_from_slice(&0u16.to_le_bytes());
    unused.extend_from_slice(&2u32.to_le_bytes());
    unused.extend_from_slice(b"{}");
    let error = parse_field_map(&unused).unwrap_err();
    assert!(
        error.to_string().contains("not used by any RID role"),
        "unexpected error: {error}"
    );
}

fn aliased_field_map_entry() -> FieldBlobEntry {
    crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 10,
        layout_fingerprint: 0,
        type_aliases: vec![2, 3],
        blob_size: 4,
        blob_alignment: 4,
        fields: vec![FieldEntry {
            replication: Default::default(),
            type_tag: DYNAMIC_TAG_I32,
            ecs_offset: 0,
            name: "Stats.Count".into(),
            aliases: vec!["Legacy.Count".into()],
        }],
        dynamic_fields: vec![DynamicFieldEntry {
            replication: Default::default(),
            kind: DynamicFieldKind::List,
            element_tag: DYNAMIC_TAG_AGGREGATE,
            key_tag: 0,
            value_tag: 0,
            name: "Items".into(),
            aliases: vec!["OldItems".into()],
            element_layout: vec![AggregateLeaf {
                path: "Current.Value".into(),
                tag: DYNAMIC_TAG_I32,
                aliases: vec!["Old.Value".into()],
            }],
            key_layout: vec![],
            value_layout: vec![],
        }],
        default_blob: vec![0; 4],
        dynamic_defaults: vec![DynamicFieldDefault {
            name: "Items".into(),
            bytes: 0i32.to_le_bytes().to_vec(),
        }],
    })
    .expect("seal canonical v8 field-map fixture")
}

#[test]
fn field_map_v8_round_trips_alias_metadata_and_resolves_type_aliases() {
    let entry = aliased_field_map_entry();
    let parsed = parse_field_map(&build_field_map_bin(std::slice::from_ref(&entry))).unwrap();
    assert_eq!(parsed.script_types, vec![entry]);
    let resource = super::FieldMapResource::from_metadata(parsed);
    assert_eq!(resource.get_by_id(2).unwrap().type_id, 10);
    assert_eq!(resource.get_by_id(3).unwrap().type_id, 10);
}

#[test]
fn field_map_v8_rejects_v5_and_invalid_alias_contracts() {
    let mut v5 = build_field_map_bin(&[]);
    v5[4..6].copy_from_slice(&5u16.to_le_bytes());
    assert!(parse_field_map(&v5)
        .unwrap_err()
        .to_string()
        .contains("unsupported field_map version: 5"));

    let mut unsorted_type_aliases = aliased_field_map_entry();
    unsorted_type_aliases.type_aliases = vec![3, 2];
    assert!(parse_field_map(&build_field_map_bin(&[unsorted_type_aliases])).is_err());

    let mut repeated_canonical = aliased_field_map_entry();
    repeated_canonical.fields[0].aliases = vec!["Stats.Count".into()];
    assert!(parse_field_map(&build_field_map_bin(&[repeated_canonical])).is_err());

    let mut unsorted_aliases = aliased_field_map_entry();
    unsorted_aliases.fields[0].aliases = vec!["Z.Count".into(), "A.Count".into()];
    assert!(parse_field_map(&build_field_map_bin(&[unsorted_aliases])).is_err());

    for reserved in ["__acacia", "__acacia.enabled"] {
        let mut reserved_alias = aliased_field_map_entry();
        reserved_alias.fields[0].aliases = vec![reserved.into()];
        let error = parse_field_map(&build_field_map_bin(&[reserved_alias])).unwrap_err();
        assert!(error
            .to_string()
            .contains("reserved script metadata namespace"));
        assert!(error.to_string().contains(reserved));
    }

    let mut reserved_canonical = aliased_field_map_entry();
    reserved_canonical.fields[0].name = "__acacia".into();
    let error = parse_field_map(&build_field_map_bin(&[reserved_canonical])).unwrap_err();
    assert!(error
        .to_string()
        .contains("reserved script metadata namespace"));

    let mut prefix_collision = aliased_field_map_entry();
    prefix_collision.dynamic_fields[0].name = "Stats.Count.More".into();
    prefix_collision.dynamic_defaults[0].name = "Stats.Count.More".into();
    assert!(parse_field_map(&build_field_map_bin(&[prefix_collision])).is_err());

    let first = aliased_field_map_entry();
    let mut second = aliased_field_map_entry();
    second.type_id = 2;
    second.type_aliases.clear();
    assert!(parse_field_map(&build_field_map_bin(&[first, second])).is_err());

    let mut invalid_utf8 = build_field_map_bin(&[aliased_field_map_entry()]);
    let offset = invalid_utf8
        .windows("Legacy.Count".len())
        .position(|window| window == b"Legacy.Count")
        .unwrap();
    invalid_utf8[offset] = 0xff;
    assert_eq!(
        parse_field_map(&invalid_utf8).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
}

#[test]
fn field_map_v8_defaults_accept_only_canonical_paths() {
    let data = replace_single_entry_defaults(
        build_field_map_bin(&[aliased_field_map_entry()]),
        r#"{"Legacy.Count":0,"Items":[]}"#,
    );
    assert!(parse_field_map(&data)
        .unwrap_err()
        .to_string()
        .contains("non-canonical field"));
}

#[test]
fn named_field_map_loader_requires_exact_manifest_entries_including_fieldless_behaviors() {
    let dir = std::env::temp_dir().join(format!(
        "acacia_named_field_map_{}_{}",
        std::process::id(),
        std::thread::current().name().unwrap_or("test")
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let current_id = xxhash_rust::xxh64::xxh64(b"Game.Current", 0);
    let legacy_id = xxhash_rust::xxh64::xxh64(b"Game.Legacy", 0);
    let fieldless_id = xxhash_rust::xxh64::xxh64(b"Game.Fieldless", 0);
    let mut current = aliased_field_map_entry();
    current.type_id = current_id;
    current.type_aliases.push(legacy_id);
    current.type_aliases.sort_unstable();
    let fieldless = crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: fieldless_id,
        layout_fingerprint: 0,
        type_aliases: vec![],
        blob_size: 0,
        blob_alignment: 1,
        fields: vec![],
        dynamic_fields: vec![],
        default_blob: vec![],
        dynamic_defaults: vec![],
    })
    .expect("seal canonical v8 field-map fixture");
    std::fs::write(
        dir.join("field_map.bin"),
        build_field_map_bin(&[current, fieldless]),
    )
    .unwrap();
    std::fs::write(
        dir.join("behavior_manifest.json"),
        format!(
            r#"{{"schemaVersion":1,"behaviors":[{{"fullName":"Game.Current","name":"Current","typeId":{current_id},"callbackMask":0,"dimension":"general"}},{{"fullName":"Game.Fieldless","name":"Fieldless","typeId":{fieldless_id},"callbackMask":0,"dimension":"general"}}]}}"#
        ),
    )
    .unwrap();

    let mut map = load_named_field_map(&dir).unwrap();
    assert_eq!(map.get_by_name("Game.Current").unwrap().type_id, current_id);
    assert_eq!(
        map.get_by_name("Game.Fieldless").unwrap().type_id,
        fieldless_id
    );
    assert_eq!(map.get_by_id(2).unwrap().type_id, current_id);
    assert!(map.get_by_name("Game.Legacy").is_none());
    assert_eq!(
        map.canonical_name_for_authored("Game.Current"),
        Some("Game.Current")
    );
    assert_eq!(
        map.canonical_name_for_authored("Game.Legacy"),
        Some("Game.Current")
    );
    assert_eq!(map.canonical_name_for_authored("Game.Unknown"), None);
    map.validate_canonical_registrations([
        ("Game.Current", current_id),
        ("Game.Fieldless", fieldless_id),
    ])
    .unwrap();
    assert!(map
        .validate_canonical_registrations([("Game.Current", 2), ("Game.Fieldless", fieldless_id),])
        .is_err());
    assert!(map
        .validate_canonical_registrations([("Game.Current", current_id)])
        .is_err());
    let current_layout = map.get_by_id(current_id).unwrap().layout_fingerprint;
    map.validate_canonical_registration("Game.Current", current_id, current_layout)
        .unwrap();
    assert!(map
        .validate_canonical_registration("Game.Current", 2, current_layout)
        .is_err());
    assert!(map
        .validate_canonical_registration("Game.Unknown", current_id, current_layout)
        .is_err());
    assert!(map
        .validate_canonical_registration("Game.Current", current_id, current_layout ^ 1)
        .is_err());
    map.register_name("Game.Current".to_string(), 2);
    map.register_name("Game.Injected".to_string(), current_id);
    assert_eq!(map.get_by_name("Game.Current").unwrap().type_id, current_id);
    assert!(map.get_by_name("Game.Injected").is_none());

    let field_map_bytes = std::fs::read(dir.join("field_map.bin")).unwrap();
    let manifest_bytes = std::fs::read(dir.join("behavior_manifest.json")).unwrap();
    let parsed = parse_named_field_map(&field_map_bytes, &manifest_bytes).unwrap();
    assert_eq!(
        parsed.get_by_name("Game.Current").unwrap().type_id,
        current_id
    );

    std::fs::write(
        dir.join("behavior_manifest.json"),
        format!(
            r#"{{"schemaVersion":1,"behaviors":[{{"fullName":"Game.Current","typeId":{current_id}}},{{"fullName":"Game.Fieldless","typeId":{fieldless_id}}},{{"fullName":"Game.AliasCollision","typeId":2}}]}}"#
        ),
    )
    .unwrap();
    assert!(load_named_field_map(&dir).is_err());

    std::fs::write(
        dir.join("behavior_manifest.json"),
        format!(
            r#"{{"schemaVersion":1,"behaviors":[{{"fullName":"Game.Current","typeId":{current_id}}}]}}"#
        ),
    )
    .unwrap();
    assert!(load_named_field_map(&dir).is_err());

    std::fs::write(
        dir.join("behavior_manifest.json"),
        format!(
            r#"{{"schemaVersion":1,"behaviors":[{{"fullName":"Game.Current","typeId":{current_id}}},{{"fullName":"Game.Fieldless","typeId":{fieldless_id}}},{{"fullName":"Game.Stale","typeId":{}}}]}}"#,
            xxhash_rust::xxh64::xxh64(b"Game.Stale", 0)
        ),
    )
    .unwrap();
    assert!(load_named_field_map(&dir).is_err());

    std::fs::write(
        dir.join("behavior_manifest.json"),
        format!(
            r#"{{"schemaVersion":1,"behaviors":[{{"fullName":"Game.Current","typeId":{fieldless_id}}},{{"fullName":"Game.Fieldless","typeId":{current_id}}}]}}"#
        ),
    )
    .unwrap();
    let error = match load_named_field_map(&dir) {
        Ok(_) => panic!("swapped behavior IDs must be rejected"),
        Err(error) => error,
    };
    assert!(error.to_string().contains("canonical xxHash64 ID"));

    std::fs::write(
        dir.join("behavior_manifest.json"),
        format!(
            r#"{{"schemaVersion":1,"behaviors":[{{"fullName":"Game.Current","typeId":{current_id}}},{{"fullName":"Game.Current","typeId":{current_id}}},{{"fullName":"Game.Fieldless","typeId":{fieldless_id}}}]}}"#
        ),
    )
    .unwrap();
    let error = match load_named_field_map(&dir) {
        Ok(_) => panic!("duplicate behavior names and IDs must be rejected"),
        Err(error) => error,
    };
    assert!(error.to_string().contains("repeats fullName"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn parse_single_entry() {
    let mut default_blob = Vec::new();
    default_blob.extend_from_slice(&12.5f32.to_le_bytes());
    default_blob.extend_from_slice(&42i32.to_le_bytes());
    let entry = crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xDEADBEEF,
        layout_fingerprint: 0,
        type_aliases: vec![],
        blob_size: 8,
        blob_alignment: 4,
        fields: vec![
            FieldEntry {
                replication: Default::default(),
                type_tag: 0,
                ecs_offset: 0,
                name: "Speed".to_owned(),
                aliases: vec![],
            },
            FieldEntry {
                replication: ReplicationPolicy::replicated(true),
                type_tag: 1,
                ecs_offset: 4,
                name: "Health".to_owned(),
                aliases: vec![],
            },
        ],
        dynamic_fields: Vec::new(),
        default_blob,
        dynamic_defaults: Vec::new(),
    })
    .expect("seal canonical v8 field-map fixture");
    let data = build_field_map_bin(std::slice::from_ref(&entry));
    let parsed = parse_field_map(&data).unwrap();
    assert_eq!(parsed.script_types.len(), 1);
    assert_eq!(parsed.script_types[0], entry);
}

#[test]
fn parse_dynamic_fields() {
    let entry = crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xD1A,
        layout_fingerprint: 0,
        type_aliases: vec![],
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![
            DynamicFieldEntry {
                replication: ReplicationPolicy::replicated(false),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
                kind: DynamicFieldKind::Scalar,
                element_tag: 0,
                key_tag: 0,
                value_tag: DYNAMIC_TAG_STRING,
                name: "LabelEmpty".to_owned(),
                aliases: vec![],
            },
            DynamicFieldEntry {
                replication: Default::default(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
                kind: DynamicFieldKind::Scalar,
                element_tag: 0,
                key_tag: 0,
                value_tag: DYNAMIC_TAG_STRING,
                name: "LabelNull".to_owned(),
                aliases: vec![],
            },
            DynamicFieldEntry {
                replication: Default::default(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
                kind: DynamicFieldKind::List,
                element_tag: DYNAMIC_TAG_I32,
                key_tag: 0,
                value_tag: 0,
                name: "ScoresEmpty".to_owned(),
                aliases: vec![],
            },
            DynamicFieldEntry {
                replication: Default::default(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
                kind: DynamicFieldKind::List,
                element_tag: DYNAMIC_TAG_I32,
                key_tag: 0,
                value_tag: 0,
                name: "ScoresNull".to_owned(),
                aliases: vec![],
            },
        ],
        default_blob: Vec::new(),
        dynamic_defaults: vec![
            DynamicFieldDefault {
                name: "LabelEmpty".to_owned(),
                bytes: 0i32.to_le_bytes().to_vec(),
            },
            DynamicFieldDefault {
                name: "LabelNull".to_owned(),
                bytes: (-1i32).to_le_bytes().to_vec(),
            },
            DynamicFieldDefault {
                name: "ScoresEmpty".to_owned(),
                bytes: 0i32.to_le_bytes().to_vec(),
            },
            DynamicFieldDefault {
                name: "ScoresNull".to_owned(),
                bytes: (-1i32).to_le_bytes().to_vec(),
            },
        ],
    })
    .expect("seal canonical v8 field-map fixture");
    let data = build_field_map_bin(std::slice::from_ref(&entry));
    let parsed = parse_field_map(&data).unwrap();
    assert_eq!(parsed.script_types, vec![entry]);
}

#[test]
fn field_map_v8_parses_math_collection_declaration_defaults() {
    assert_eq!(VERSION, 8);
    let mut default = 1i32.to_le_bytes().to_vec();
    for component in [1.25f32, -2.5, 3.75] {
        default.extend_from_slice(&component.to_le_bytes());
    }
    let entry = crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0x0A7A,
        layout_fingerprint: 0,
        type_aliases: vec![],
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![DynamicFieldEntry {
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
            kind: DynamicFieldKind::List,
            element_tag: DYNAMIC_TAG_VECTOR3,
            key_tag: 0,
            value_tag: 0,
            name: "Positions".to_owned(),
            aliases: vec![],
        }],
        default_blob: Vec::new(),
        dynamic_defaults: vec![DynamicFieldDefault {
            name: "Positions".to_owned(),
            bytes: default,
        }],
    })
    .expect("seal canonical v8 field-map fixture");

    let parsed = parse_field_map(&build_field_map_bin(std::slice::from_ref(&entry))).unwrap();
    assert_eq!(parsed.script_types, vec![entry]);
}

#[test]
fn field_map_rejects_malformed_math_collection_declaration_defaults() {
    let entry = crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0x0A7B,
        layout_fingerprint: 0,
        type_aliases: vec![],
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![DynamicFieldEntry {
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
            kind: DynamicFieldKind::List,
            element_tag: DYNAMIC_TAG_VECTOR3,
            key_tag: 0,
            value_tag: 0,
            name: "Positions".to_owned(),
            aliases: vec![],
        }],
        default_blob: Vec::new(),
        dynamic_defaults: vec![DynamicFieldDefault {
            name: "Positions".to_owned(),
            bytes: 0i32.to_le_bytes().to_vec(),
        }],
    })
    .expect("seal canonical v8 field-map fixture");
    let data = replace_single_entry_defaults(
        build_field_map_bin(&[entry]),
        r#"{"Positions":[[1.0,2.0]]}"#,
    );

    let error = parse_field_map(&data).unwrap_err();
    assert!(error
        .to_string()
        .contains("dynamic scalar tag 9 must be an array of exactly 3 numbers"));
}

#[test]
fn field_map_rejects_unsupported_dynamic_tags_before_null_or_empty_defaults() {
    const UNSUPPORTED_TAG: u8 = 23;
    let cases = [
        (
            DynamicFieldEntry {
                replication: Default::default(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
                kind: DynamicFieldKind::Scalar,
                element_tag: 0,
                key_tag: 0,
                value_tag: UNSUPPORTED_TAG,
                name: "Scalar".to_owned(),
                aliases: vec![],
            },
            serde_json::Value::Null,
            "unsupported tag 23",
        ),
        (
            DynamicFieldEntry {
                replication: Default::default(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
                kind: DynamicFieldKind::Array,
                element_tag: UNSUPPORTED_TAG,
                key_tag: 0,
                value_tag: 0,
                name: "Array".to_owned(),
                aliases: vec![],
            },
            serde_json::Value::Null,
            "unsupported tag 23",
        ),
        (
            DynamicFieldEntry {
                replication: Default::default(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
                kind: DynamicFieldKind::List,
                element_tag: UNSUPPORTED_TAG,
                key_tag: 0,
                value_tag: 0,
                name: "List".to_owned(),
                aliases: vec![],
            },
            serde_json::json!([]),
            "unsupported tag 23",
        ),
        (
            DynamicFieldEntry {
                replication: Default::default(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
                kind: DynamicFieldKind::Dictionary,
                element_tag: 0,
                key_tag: UNSUPPORTED_TAG,
                value_tag: DYNAMIC_TAG_I32,
                name: "DictionaryKey".to_owned(),
                aliases: vec![],
            },
            serde_json::Value::Null,
            "unsupported dictionary key tag 23",
        ),
        (
            DynamicFieldEntry {
                replication: Default::default(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
                kind: DynamicFieldKind::Dictionary,
                element_tag: 0,
                key_tag: DYNAMIC_TAG_I32,
                value_tag: UNSUPPORTED_TAG,
                name: "DictionaryValue".to_owned(),
                aliases: vec![],
            },
            serde_json::json!([]),
            "unsupported tag 23",
        ),
        (
            DynamicFieldEntry {
                replication: Default::default(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
                kind: DynamicFieldKind::Set,
                element_tag: UNSUPPORTED_TAG,
                key_tag: 0,
                value_tag: 0,
                name: "Set".to_owned(),
                aliases: vec![],
            },
            serde_json::Value::Null,
            "unsupported tag 23",
        ),
    ];

    for (field, default, expected) in cases {
        let error = parse_field_map(&build_single_dynamic_field_map(&field, default)).unwrap_err();
        assert!(
            error.to_string().contains(expected),
            "unexpected error for {}: {error}",
            field.name
        );
    }
}

#[test]
fn field_map_rejects_tags_in_roles_unused_by_the_dynamic_kind() {
    let cases = [
        DynamicFieldEntry {
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
            kind: DynamicFieldKind::Scalar,
            element_tag: DYNAMIC_TAG_I32,
            key_tag: DYNAMIC_TAG_I32,
            value_tag: DYNAMIC_TAG_STRING,
            name: "Scalar".to_owned(),
            aliases: vec![],
        },
        DynamicFieldEntry {
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
            kind: DynamicFieldKind::Array,
            element_tag: DYNAMIC_TAG_VECTOR2,
            key_tag: DYNAMIC_TAG_I32,
            value_tag: DYNAMIC_TAG_I32,
            name: "Array".to_owned(),
            aliases: vec![],
        },
        DynamicFieldEntry {
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
            kind: DynamicFieldKind::List,
            element_tag: DYNAMIC_TAG_VECTOR3,
            key_tag: DYNAMIC_TAG_I32,
            value_tag: DYNAMIC_TAG_I32,
            name: "List".to_owned(),
            aliases: vec![],
        },
        DynamicFieldEntry {
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
            kind: DynamicFieldKind::Dictionary,
            element_tag: DYNAMIC_TAG_I32,
            key_tag: DYNAMIC_TAG_VECTOR2,
            value_tag: DYNAMIC_TAG_QUATERNION,
            name: "Dictionary".to_owned(),
            aliases: vec![],
        },
        DynamicFieldEntry {
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
            kind: DynamicFieldKind::Set,
            element_tag: DYNAMIC_TAG_VECTOR4,
            key_tag: DYNAMIC_TAG_I32,
            value_tag: DYNAMIC_TAG_I32,
            name: "Set".to_owned(),
            aliases: vec![],
        },
    ];

    for field in cases {
        let error = parse_field_map(&build_single_dynamic_field_map(
            &field,
            serde_json::Value::Null,
        ))
        .unwrap_err();
        assert!(
            error.to_string().contains("unused"),
            "unexpected error for {}: {error}",
            field.name
        );
    }
}

#[test]
fn field_map_rejects_reference_tags_as_dictionary_keys() {
    for key_tag in [FIELD_TAG_ASSET_REF, FIELD_TAG_NODE_REF] {
        let field = DynamicFieldEntry {
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
            kind: DynamicFieldKind::Dictionary,
            element_tag: 0,
            key_tag,
            value_tag: DYNAMIC_TAG_QUATERNION,
            name: "References".to_owned(),
            aliases: vec![],
        };
        let error = parse_field_map(&build_single_dynamic_field_map(
            &field,
            serde_json::Value::Null,
        ))
        .unwrap_err();
        assert!(error
            .to_string()
            .contains(&format!("unsupported dictionary key tag {key_tag}")));
    }
    let rid_key = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: vec![],
        key_layout: vec![],
        value_layout: vec![],
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: FIELD_TAG_REFERENCE_RID,
        value_tag: DYNAMIC_TAG_I32,
        name: "RidKeys".into(),
        aliases: vec![],
    };
    assert!(parse_field_map(&build_single_dynamic_field_map(
        &rid_key,
        serde_json::Value::Null,
    ))
    .unwrap_err()
    .to_string()
    .contains("dictionary key"));
}

#[test]
fn parse_seeds_native_dictionary_defaults() {
    let entry = crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xD1C7,
        layout_fingerprint: 0,
        type_aliases: vec![],
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![DynamicFieldEntry {
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
            kind: DynamicFieldKind::Dictionary,
            element_tag: 0,
            key_tag: DYNAMIC_TAG_STRING,
            value_tag: DYNAMIC_TAG_I32,
            name: "Lookup".to_owned(),
            aliases: vec![],
        }],
        default_blob: Vec::new(),
        dynamic_defaults: vec![DynamicFieldDefault {
            name: "Lookup".to_owned(),
            bytes: (-1i32).to_le_bytes().to_vec(),
        }],
    })
    .expect("seal canonical v8 field-map fixture");

    let parsed = parse_field_map(&build_field_map_bin(std::slice::from_ref(&entry))).unwrap();
    assert_eq!(parsed.script_types, vec![entry]);
}

#[test]
fn parse_accepts_ordered_pair_defaults_for_string_key_dictionaries() {
    let entry = crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xD1C8,
        layout_fingerprint: 0,
        type_aliases: vec![],
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![DynamicFieldEntry {
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
            kind: DynamicFieldKind::Dictionary,
            element_tag: 0,
            key_tag: DYNAMIC_TAG_STRING,
            value_tag: DYNAMIC_TAG_I32,
            name: "Lookup".to_owned(),
            aliases: vec![],
        }],
        default_blob: Vec::new(),
        dynamic_defaults: vec![DynamicFieldDefault {
            name: "Lookup".to_owned(),
            bytes: (-1i32).to_le_bytes().to_vec(),
        }],
    })
    .expect("seal canonical v8 field-map fixture");
    let data = replace_single_entry_defaults(
        build_field_map_bin(&[entry]),
        r#"{"Lookup":[["beta",2],["alpha",1]]}"#,
    );

    let parsed = parse_field_map(&data).unwrap();
    let mut expected = 2i32.to_le_bytes().to_vec();
    expected.extend_from_slice(&4i32.to_le_bytes());
    expected.extend_from_slice(b"beta");
    expected.extend_from_slice(&2i32.to_le_bytes());
    expected.extend_from_slice(&5i32.to_le_bytes());
    expected.extend_from_slice(b"alpha");
    expected.extend_from_slice(&1i32.to_le_bytes());
    assert_eq!(parsed.script_types[0].dynamic_defaults[0].bytes, expected);
}

#[test]
fn parse_rejects_json_object_dictionary_declaration_defaults() {
    let entry = crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xD1C9,
        layout_fingerprint: 0,
        type_aliases: vec![],
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![DynamicFieldEntry {
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
            kind: DynamicFieldKind::Dictionary,
            element_tag: 0,
            key_tag: DYNAMIC_TAG_STRING,
            value_tag: DYNAMIC_TAG_I32,
            name: "Lookup".to_owned(),
            aliases: vec![],
        }],
        default_blob: Vec::new(),
        dynamic_defaults: vec![DynamicFieldDefault {
            name: "Lookup".to_owned(),
            bytes: (-1i32).to_le_bytes().to_vec(),
        }],
    })
    .expect("seal canonical v8 field-map fixture");
    let data = replace_single_entry_defaults(
        build_field_map_bin(&[entry]),
        r#"{"Lookup":{"beta":2,"alpha":1}}"#,
    );

    let error = parse_field_map(&data).unwrap_err();
    assert!(error
        .to_string()
        .contains("declaration default for Lookup must be an array or null"));
}

#[test]
fn field_map_v8_parses_set_kind_and_declaration_default() {
    assert_eq!(VERSION, 8);
    let mut default = 1i32.to_le_bytes().to_vec();
    default.extend_from_slice(&7i32.to_le_bytes());
    let entry = crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0x5E7,
        layout_fingerprint: 0,
        type_aliases: vec![],
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![DynamicFieldEntry {
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
            kind: DynamicFieldKind::Set,
            element_tag: DYNAMIC_TAG_I32,
            key_tag: 0,
            value_tag: 0,
            name: "Values".to_owned(),
            aliases: vec![],
        }],
        default_blob: Vec::new(),
        dynamic_defaults: vec![DynamicFieldDefault {
            name: "Values".to_owned(),
            bytes: default,
        }],
    })
    .expect("seal canonical v8 field-map fixture");

    let parsed = parse_field_map(&build_field_map_bin(std::slice::from_ref(&entry))).unwrap();
    assert_eq!(parsed.script_types, vec![entry]);
}

#[test]
fn parse_does_not_seed_unwoven_dynamic_scalar_defaults() {
    let entry = crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xD1C8,
        layout_fingerprint: 0,
        type_aliases: vec![],
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![DynamicFieldEntry {
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
            kind: DynamicFieldKind::Scalar,
            element_tag: 0,
            key_tag: 0,
            value_tag: DYNAMIC_TAG_CHAR,
            name: "Letter".to_owned(),
            aliases: vec![],
        }],
        default_blob: Vec::new(),
        dynamic_defaults: Vec::new(),
    })
    .expect("seal canonical v8 field-map fixture");

    let parsed = parse_field_map(&build_field_map_bin(std::slice::from_ref(&entry))).unwrap();
    assert_eq!(parsed.script_types, vec![entry]);
}

#[test]
fn parse_rejects_malformed_fixed_declaration_default() {
    let entry = crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xBAD1,
        layout_fingerprint: 0,
        type_aliases: vec![],
        blob_size: 4,
        blob_alignment: 4,
        fields: vec![FieldEntry {
            replication: Default::default(),
            type_tag: 0,
            ecs_offset: 0,
            name: "Speed".to_owned(),
            aliases: vec![],
        }],
        dynamic_fields: Vec::new(),
        default_blob: vec![0; 4],
        dynamic_defaults: Vec::new(),
    })
    .expect("seal canonical v8 field-map fixture");
    let data =
        replace_single_entry_defaults(build_field_map_bin(&[entry]), r#"{"Speed":"not-a-number"}"#);
    let error = parse_field_map(&data).unwrap_err();
    assert!(error.to_string().contains("fixed field Speed"));
}

#[test]
fn parse_accepts_csharp_round_trip_text_for_f32_max() {
    let entry = crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xF32A,
        layout_fingerprint: 0,
        type_aliases: vec![],
        blob_size: 12,
        blob_alignment: 4,
        fields: vec![
            FieldEntry {
                replication: Default::default(),
                type_tag: 0,
                ecs_offset: 0,
                name: "Scalar".to_owned(),
                aliases: vec![],
            },
            FieldEntry {
                replication: Default::default(),
                type_tag: 8,
                ecs_offset: 4,
                name: "Vector".to_owned(),
                aliases: vec![],
            },
        ],
        dynamic_fields: Vec::new(),
        default_blob: vec![0; 12],
        dynamic_defaults: Vec::new(),
    })
    .expect("seal canonical v8 field-map fixture");
    let data = replace_single_entry_defaults(
        build_field_map_bin(&[entry]),
        r#"{"Scalar":3.4028235e38,"Vector":[3.4028235e38,-3.4028235e38]}"#,
    );
    let parsed = parse_field_map(&data).unwrap();
    let blob = &parsed.script_types[0].default_blob;
    assert_eq!(f32::from_le_bytes(blob[0..4].try_into().unwrap()), f32::MAX);
    assert_eq!(f32::from_le_bytes(blob[4..8].try_into().unwrap()), f32::MAX);
    assert_eq!(
        f32::from_le_bytes(blob[8..12].try_into().unwrap()),
        -f32::MAX
    );
}

#[test]
fn parse_accepts_csharp_round_trip_text_for_dynamic_f32_max() {
    let field = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Array,
        element_tag: super::DYNAMIC_TAG_F32,
        key_tag: 0,
        value_tag: 0,
        name: "Values".to_owned(),
        aliases: vec![],
    };
    let entry = crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xF32B,
        layout_fingerprint: 0,
        type_aliases: vec![],
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![field],
        default_blob: Vec::new(),
        dynamic_defaults: vec![DynamicFieldDefault {
            name: "Values".to_owned(),
            bytes: 0i32.to_le_bytes().to_vec(),
        }],
    })
    .expect("seal canonical v8 field-map fixture");
    let data = replace_single_entry_defaults(
        build_field_map_bin(&[entry]),
        r#"{"Values":[3.4028235e38]}"#,
    );
    let parsed = parse_field_map(&data).unwrap();
    let bytes = &parsed.script_types[0].dynamic_defaults[0].bytes;
    assert_eq!(i32::from_le_bytes(bytes[0..4].try_into().unwrap()), 1);
    assert_eq!(
        f32::from_le_bytes(bytes[4..8].try_into().unwrap()),
        f32::MAX
    );
}

#[test]
fn parse_rejects_out_of_range_dynamic_float_default() {
    let field = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Array,
        element_tag: super::DYNAMIC_TAG_F32,
        key_tag: 0,
        value_tag: 0,
        name: "Values".to_owned(),
        aliases: vec![],
    };
    let mut bytes = 1i32.to_le_bytes().to_vec();
    bytes.extend_from_slice(&1.0f32.to_le_bytes());
    let entry = crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xBAD2,
        layout_fingerprint: 0,
        type_aliases: vec![],
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![field],
        default_blob: Vec::new(),
        dynamic_defaults: vec![DynamicFieldDefault {
            name: "Values".to_owned(),
            bytes,
        }],
    })
    .expect("seal canonical v8 field-map fixture");
    let data =
        replace_single_entry_defaults(build_field_map_bin(&[entry]), r#"{"Values":[1e300]}"#);
    assert!(parse_field_map(&data).is_err());
}

#[test]
fn parse_rejects_invalid_dynamic_reference_default() {
    let field = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::List,
        element_tag: FIELD_TAG_NODE_REF,
        key_tag: 0,
        value_tag: 0,
        name: "Targets".to_owned(),
        aliases: vec![],
    };
    let mut bytes = 1i32.to_le_bytes().to_vec();
    bytes.extend_from_slice(&[0; 16]);
    let entry = crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xBAD3,
        layout_fingerprint: 0,
        type_aliases: vec![],
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![field],
        default_blob: Vec::new(),
        dynamic_defaults: vec![DynamicFieldDefault {
            name: "Targets".to_owned(),
            bytes,
        }],
    })
    .expect("seal canonical v8 field-map fixture");
    let data = replace_single_entry_defaults(
        build_field_map_bin(&[entry]),
        r#"{"Targets":["not-a-uuid"]}"#,
    );
    assert!(parse_field_map(&data).is_err());
}

#[test]
fn parse_multiple_entries() {
    let entries = vec![
        crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            network_schema_id: 0,
            type_id: 1,
            layout_fingerprint: 0,
            type_aliases: vec![],
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                replication: Default::default(),
                type_tag: 0,
                ecs_offset: 0,
                name: "Value".to_owned(),
                aliases: vec![],
            }],
            dynamic_fields: Vec::new(),
            default_blob: vec![0; 4],
            dynamic_defaults: Vec::new(),
        })
        .expect("seal canonical v8 field-map fixture"),
        crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            network_schema_id: 0,
            type_id: 2,
            layout_fingerprint: 0,
            type_aliases: vec![],
            blob_size: 16,
            blob_alignment: 8,
            fields: vec![FieldEntry {
                replication: Default::default(),
                type_tag: 3,
                ecs_offset: 0,
                name: "Position".to_owned(),
                aliases: vec![],
            }],
            dynamic_fields: Vec::new(),
            default_blob: vec![0; 16],
            dynamic_defaults: Vec::new(),
        })
        .expect("seal canonical v8 field-map fixture"),
    ];
    let data = build_field_map_bin(&entries);
    let parsed = parse_field_map(&data).unwrap();
    assert_eq!(parsed.script_types, entries);
}

#[test]
fn bad_magic_returns_error() {
    let data = b"XXXX\x01\x00\x00\x00";
    let result = parse_field_map(data);
    assert!(result.is_err());
}

#[test]
fn unsupported_version_returns_error() {
    for version in [3u16, 99] {
        let mut data = Vec::new();
        data.extend_from_slice(MAGIC);
        data.extend_from_slice(&version.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        let error = parse_field_map(&data).unwrap_err();
        assert!(error
            .to_string()
            .contains(&format!("unsupported field_map version: {version}")));
    }
}

#[test]
fn field_map_v8_rejects_truncated_layouts_and_trailing_bytes() {
    let field = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::List,
        element_tag: DYNAMIC_TAG_I32,
        key_tag: 0,
        value_tag: 0,
        name: "Values".to_owned(),
        aliases: vec![],
    };
    let mut truncated = build_single_dynamic_field_map(&field, serde_json::json!([]));
    let layout_start = truncated
        .windows(field.name.len())
        .position(|window| window == field.name.as_bytes())
        .expect("dynamic field name")
        + field.name.len()
        + 2;
    truncated.truncate(layout_start);
    truncated.extend_from_slice(&1u16.to_le_bytes());
    truncated.push(DYNAMIC_TAG_I32);
    truncated.extend_from_slice(&u16::MAX.to_le_bytes());
    truncated.extend_from_slice(&5u16.to_le_bytes());
    truncated.extend_from_slice(b"ab");
    let error = parse_field_map(&truncated).unwrap_err();
    assert_eq!(
        error.kind(),
        std::io::ErrorKind::UnexpectedEof,
        "unexpected error: {error}"
    );

    let mut trailing = build_field_map_bin(&[]);
    trailing.push(0);
    assert!(parse_field_map(&trailing)
        .unwrap_err()
        .to_string()
        .contains("trailing bytes"));
}

#[test]
fn load_missing_file_returns_empty() {
    let path = Path::new("/tmp/nonexistent_field_map.bin");
    let entries = load_field_map(path).unwrap();
    assert!(entries.script_types.is_empty());
}

#[test]
fn blob_to_toml_basic_types() {
    let fields = vec![
        FieldEntry {
            replication: Default::default(),
            type_tag: 0,
            ecs_offset: 0,
            name: "Speed".to_owned(),
            aliases: vec![],
        },
        FieldEntry {
            replication: Default::default(),
            type_tag: 1,
            ecs_offset: 4,
            name: "Health".to_owned(),
            aliases: vec![],
        },
    ];
    let mut blob = vec![0u8; 8];
    blob[0..4].copy_from_slice(&5.0f32.to_le_bytes());
    blob[4..8].copy_from_slice(&100i32.to_le_bytes());

    let table = blob_to_toml(&blob, &fields);
    assert_eq!(table.get("Speed").unwrap().as_float().unwrap(), 5.0);
    assert_eq!(table.get("Health").unwrap().as_integer().unwrap(), 100);
}

#[test]
fn blob_to_toml_bool_field() {
    let fields = vec![FieldEntry {
        replication: Default::default(),
        type_tag: 2,
        ecs_offset: 0,
        name: "Active".to_owned(),
        aliases: vec![],
    }];
    let blob = vec![1u8];
    let table = blob_to_toml(&blob, &fields);
    assert!(table.get("Active").unwrap().as_bool().unwrap());
}

#[test]
fn blob_to_toml_vec3_field() {
    let fields = vec![FieldEntry {
        replication: Default::default(),
        type_tag: 9,
        ecs_offset: 0,
        name: "Position".to_owned(),
        aliases: vec![],
    }];
    let mut blob = vec![0u8; 12];
    blob[0..4].copy_from_slice(&1.0f32.to_le_bytes());
    blob[4..8].copy_from_slice(&2.0f32.to_le_bytes());
    blob[8..12].copy_from_slice(&3.0f32.to_le_bytes());

    let table = blob_to_toml(&blob, &fields);
    let arr = table.get("Position").unwrap().as_array().unwrap();
    assert_eq!(arr.len(), 3);
    assert_eq!(arr[0].as_float().unwrap(), 1.0);
    assert_eq!(arr[1].as_float().unwrap(), 2.0);
    assert_eq!(arr[2].as_float().unwrap(), 3.0);
}

#[test]
fn toml_to_blob_basic_types() {
    let fields = vec![
        FieldEntry {
            replication: Default::default(),
            type_tag: 0,
            ecs_offset: 0,
            name: "Speed".to_owned(),
            aliases: vec![],
        },
        FieldEntry {
            replication: Default::default(),
            type_tag: 1,
            ecs_offset: 4,
            name: "Health".to_owned(),
            aliases: vec![],
        },
    ];
    let mut table = toml::Table::new();
    table.insert("Speed".to_owned(), toml::Value::Float(5.0));
    table.insert("Health".to_owned(), toml::Value::Integer(100));

    let blob = toml_to_blob(&table, &fields, 8);
    let speed = f32::from_le_bytes(blob[0..4].try_into().unwrap());
    let health = i32::from_le_bytes(blob[4..8].try_into().unwrap());
    assert_eq!(speed, 5.0);
    assert_eq!(health, 100);
}

#[test]
fn toml_to_blob_missing_key_stays_zero() {
    let fields = vec![
        FieldEntry {
            replication: Default::default(),
            type_tag: 0,
            ecs_offset: 0,
            name: "Speed".to_owned(),
            aliases: vec![],
        },
        FieldEntry {
            replication: Default::default(),
            type_tag: 1,
            ecs_offset: 4,
            name: "Health".to_owned(),
            aliases: vec![],
        },
    ];
    let mut table = toml::Table::new();
    table.insert("Speed".to_owned(), toml::Value::Float(3.0));

    let blob = toml_to_blob(&table, &fields, 8);
    let speed = f32::from_le_bytes(blob[0..4].try_into().unwrap());
    let health = i32::from_le_bytes(blob[4..8].try_into().unwrap());
    assert_eq!(speed, 3.0);
    assert_eq!(health, 0);
}

#[test]
fn asset_ref_blob_toml_round_trip() {
    let fields = vec![FieldEntry {
        replication: Default::default(),
        type_tag: FIELD_TAG_ASSET_REF,
        ecs_offset: 0,
        name: "Prefab".to_owned(),
        aliases: vec![],
    }];
    let asset_id = uuid::Uuid::parse_str("6f9619ff-8b86-d011-b42d-00cf4fc964ff").unwrap();
    let mut original = vec![0u8; 16];
    original.copy_from_slice(asset_id.as_bytes());

    let table = blob_to_toml(&original, &fields);
    assert_eq!(
        table.get("Prefab").and_then(toml::Value::as_str),
        Some("6f9619ff-8b86-d011-b42d-00cf4fc964ff")
    );

    let restored = toml_to_blob(&table, &fields, 16);
    assert_eq!(restored, original);
}

#[test]
fn empty_asset_ref_blob_serializes_as_empty_string() {
    let fields = vec![FieldEntry {
        replication: Default::default(),
        type_tag: FIELD_TAG_ASSET_REF,
        ecs_offset: 0,
        name: "Prefab".to_owned(),
        aliases: vec![],
    }];

    let table = blob_to_toml(&[0u8; 16], &fields);
    assert_eq!(table.get("Prefab").and_then(toml::Value::as_str), Some(""));

    let restored = toml_to_blob(&table, &fields, 16);
    assert_eq!(restored, vec![0u8; 16]);
}

#[test]
fn node_ref_blob_toml_round_trip() {
    let fields = vec![FieldEntry {
        replication: Default::default(),
        type_tag: FIELD_TAG_NODE_REF,
        ecs_offset: 0,
        name: "TargetNode".to_owned(),
        aliases: vec![],
    }];
    let node_id = uuid::Uuid::parse_str("6f9619ff-8b86-d011-b42d-00cf4fc964ff").unwrap();
    let mut original = vec![0u8; 16];
    original.copy_from_slice(node_id.as_bytes());

    let table = blob_to_toml(&original, &fields);
    assert_eq!(
        table.get("TargetNode").and_then(toml::Value::as_str),
        Some("6f9619ff-8b86-d011-b42d-00cf4fc964ff")
    );

    let restored = toml_to_blob(&table, &fields, 16);
    assert_eq!(restored, original);
}

#[test]
fn empty_node_ref_blob_serializes_as_empty_string() {
    let fields = vec![FieldEntry {
        replication: Default::default(),
        type_tag: FIELD_TAG_NODE_REF,
        ecs_offset: 0,
        name: "TargetNode".to_owned(),
        aliases: vec![],
    }];

    let table = blob_to_toml(&[0u8; 16], &fields);
    assert_eq!(
        table.get("TargetNode").and_then(toml::Value::as_str),
        Some("")
    );

    let restored = toml_to_blob(&table, &fields, 16);
    assert_eq!(restored, vec![0u8; 16]);
}

#[test]
fn blob_toml_round_trip() {
    let fields = vec![
        FieldEntry {
            replication: Default::default(),
            type_tag: 0,
            ecs_offset: 0,
            name: "Speed".to_owned(),
            aliases: vec![],
        },
        FieldEntry {
            replication: Default::default(),
            type_tag: 1,
            ecs_offset: 4,
            name: "Health".to_owned(),
            aliases: vec![],
        },
        FieldEntry {
            replication: Default::default(),
            type_tag: 2,
            ecs_offset: 8,
            name: "Active".to_owned(),
            aliases: vec![],
        },
    ];
    let mut original = vec![0u8; 12];
    original[0..4].copy_from_slice(&7.5f32.to_le_bytes());
    original[4..8].copy_from_slice(&42i32.to_le_bytes());
    original[8] = 1;

    let table = blob_to_toml(&original, &fields);
    let restored = toml_to_blob(&table, &fields, 12);

    assert_eq!(original[0..9], restored[0..9]);
}

#[test]
fn extended_fixed_integer_tags_round_trip_through_defaults_and_toml() {
    let fields = vec![
        FieldEntry {
            replication: Default::default(),
            type_tag: DYNAMIC_TAG_I8,
            ecs_offset: 0,
            name: "Bias".to_owned(),
            aliases: vec![],
        },
        FieldEntry {
            replication: Default::default(),
            type_tag: DYNAMIC_TAG_U16,
            ecs_offset: 2,
            name: "Capacity".to_owned(),
            aliases: vec![],
        },
        FieldEntry {
            replication: Default::default(),
            type_tag: DYNAMIC_TAG_CHAR,
            ecs_offset: 4,
            name: "Marker".to_owned(),
            aliases: vec![],
        },
    ];
    let mut default_blob = vec![0u8; 6];
    default_blob[0] = (-7i8).to_le_bytes()[0];
    default_blob[2..4].copy_from_slice(&65000u16.to_le_bytes());
    default_blob[4..6].copy_from_slice(&937u16.to_le_bytes());
    let entry = crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xE17E,
        layout_fingerprint: 0,
        type_aliases: vec![],
        blob_size: 6,
        blob_alignment: 2,
        fields,
        dynamic_fields: Vec::new(),
        default_blob,
        dynamic_defaults: Vec::new(),
    })
    .expect("seal canonical v8 field-map fixture");

    let parsed = parse_field_map(&build_field_map_bin(std::slice::from_ref(&entry))).unwrap();
    assert_eq!(parsed.script_types, vec![entry.clone()]);

    let table = blob_to_toml(&entry.default_blob, &entry.fields);
    assert_eq!(table["Bias"].as_integer(), Some(-7));
    assert_eq!(table["Capacity"].as_integer(), Some(65000));
    assert_eq!(table["Marker"].as_integer(), Some(937));
    assert_eq!(
        toml_to_blob(&table, &entry.fields, entry.blob_size as usize),
        entry.default_blob
    );
    let mut strict_blob = vec![0u8; entry.blob_size as usize];
    try_apply_toml_to_blob(&table, &entry.fields, &mut strict_blob).unwrap();
    assert_eq!(strict_blob, entry.default_blob);

    let mut invalid = table;
    invalid.insert("Bias".to_owned(), toml::Value::Integer(128));
    assert!(try_apply_toml_to_blob(
        &invalid,
        &entry.fields,
        &mut vec![0u8; entry.blob_size as usize]
    )
    .unwrap_err()
    .contains("must be an i8"));
}

#[test]
fn u64_values_above_i64_max_round_trip_as_toml_strings() {
    let fields = vec![FieldEntry {
        replication: Default::default(),
        type_tag: 7,
        ecs_offset: 0,
        name: "Mask".to_owned(),
        aliases: vec![],
    }];
    let original_value = i64::MAX as u64 + 42;
    let mut original = vec![0u8; 8];
    original.copy_from_slice(&original_value.to_le_bytes());

    let table = blob_to_toml(&original, &fields);
    let expected = original_value.to_string();
    assert_eq!(
        table.get("Mask").and_then(toml::Value::as_str),
        Some(expected.as_str())
    );

    let restored = toml_to_blob(&table, &fields, 8);
    assert_eq!(
        u64::from_le_bytes(restored[0..8].try_into().unwrap()),
        original_value
    );
}

#[test]
fn dynamic_binary_toml_round_trip() {
    let field = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::List,
        element_tag: DYNAMIC_TAG_STRING,
        key_tag: 0,
        value_tag: 0,
        name: "Tags".to_owned(),
        aliases: vec![],
    };
    let value = toml::Value::Array(vec![
        toml::Value::String("alpha".to_owned()),
        toml::Value::String("beta".to_owned()),
    ]);

    let bytes = dynamic_toml_to_binary(&value, &field).unwrap();
    let restored = dynamic_binary_to_toml(&bytes, &field).unwrap();

    assert_eq!(restored, value);
}

#[test]
fn dynamic_math_collections_round_trip_exact_nested_vectors() {
    fn vector(components: &[f32]) -> toml::Value {
        toml::Value::Array(
            components
                .iter()
                .copied()
                .map(f64::from)
                .map(toml::Value::Float)
                .collect(),
        )
    }

    for (tag, value, width) in [
        (DYNAMIC_TAG_VECTOR2, vector(&[1.25, -2.5]), 8),
        (DYNAMIC_TAG_VECTOR3, vector(&[1.0, 2.0, 3.0]), 12),
        (DYNAMIC_TAG_VECTOR4, vector(&[1.0, 2.0, 3.0, 4.0]), 16),
        (DYNAMIC_TAG_QUATERNION, vector(&[0.1, 0.2, 0.3, 0.9]), 16),
    ] {
        let field = DynamicFieldEntry {
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
            kind: DynamicFieldKind::List,
            element_tag: tag,
            key_tag: 0,
            value_tag: 0,
            name: "Values".to_owned(),
            aliases: vec![],
        };
        let authored = toml::Value::Array(vec![value]);
        let bytes = dynamic_toml_to_binary(&authored, &field).unwrap();
        assert_eq!(bytes.len(), 4 + width);
        assert_eq!(dynamic_binary_to_toml(&bytes, &field), Some(authored));
    }
}

#[test]
fn dynamic_math_values_require_exact_component_counts_and_payload_widths() {
    let field = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::List,
        element_tag: DYNAMIC_TAG_VECTOR3,
        key_tag: 0,
        value_tag: 0,
        name: "Positions".to_owned(),
        aliases: vec![],
    };
    let too_short = toml::Value::Array(vec![toml::Value::Array(vec![
        toml::Value::Float(1.0),
        toml::Value::Float(2.0),
    ])]);
    assert_eq!(dynamic_toml_to_binary(&too_short, &field), None);

    let mut truncated = 1i32.to_le_bytes().to_vec();
    truncated.extend_from_slice(&[0; 8]);
    assert_eq!(dynamic_binary_to_toml(&truncated, &field), None);
}

#[test]
fn vector_dictionary_and_set_normalization_match_managed_equality() {
    let vector =
        |x: f64, y: f64| toml::Value::Array(vec![toml::Value::Float(x), toml::Value::Float(y)]);
    let dictionary = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_VECTOR2,
        value_tag: DYNAMIC_TAG_I32,
        name: "Lookup".to_owned(),
        aliases: vec![],
    };
    let rows = toml::Value::Array(vec![
        dictionary_row(vector(0.0, 2.0), toml::Value::Integer(10)),
        dictionary_row(vector(-0.0, 2.0), toml::Value::Integer(20)),
    ]);
    let bytes = dynamic_toml_to_binary(&rows, &dictionary).unwrap();
    assert_eq!(i32::from_le_bytes(bytes[..4].try_into().unwrap()), 1);
    let decoded = dynamic_binary_to_toml(&bytes, &dictionary).unwrap();
    let decoded = decoded.as_array().unwrap();
    assert_eq!(decoded.len(), 1);
    assert_eq!(
        decoded[0]
            .as_table()
            .and_then(|row| row.get("Value"))
            .and_then(toml::Value::as_integer),
        Some(20)
    );

    let set = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Set,
        element_tag: DYNAMIC_TAG_QUATERNION,
        key_tag: 0,
        value_tag: 0,
        name: "Rotations".to_owned(),
        aliases: vec![],
    };
    let rotations = toml::Value::Array(vec![
        toml::Value::Array(
            [0.1, 0.2, 0.3, 0.9]
                .into_iter()
                .map(toml::Value::Float)
                .collect(),
        ),
        toml::Value::Array(
            [-0.1, -0.2, -0.3, -0.9]
                .into_iter()
                .map(toml::Value::Float)
                .collect(),
        ),
    ]);
    let bytes = dynamic_toml_to_binary(&rotations, &set).unwrap();
    assert_eq!(i32::from_le_bytes(bytes[..4].try_into().unwrap()), 2);
}

#[test]
fn dictionary_wire_uses_ordered_row_tables_for_every_key_type() {
    let string_field = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_STRING,
        value_tag: DYNAMIC_TAG_I32,
        name: "Lookup".to_owned(),
        aliases: vec![],
    };
    let rows = toml::Value::Array(vec![dictionary_row(
        toml::Value::String("one".to_owned()),
        toml::Value::Integer(10),
    )]);
    let bytes = dynamic_toml_to_binary(&rows, &string_field).unwrap();
    assert_eq!(
        bytes,
        vec![1, 0, 0, 0, 3, 0, 0, 0, b'o', b'n', b'e', 10, 0, 0, 0]
    );
    assert_eq!(dynamic_binary_to_toml(&bytes, &string_field), Some(rows));

    let integer_field = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_I32,
        value_tag: DYNAMIC_TAG_I32,
        name: "Lookup".to_owned(),
        aliases: vec![],
    };
    let rows = toml::Value::Array(vec![
        dictionary_row(toml::Value::Integer(1), toml::Value::Integer(10)),
        dictionary_row(toml::Value::Integer(2), toml::Value::Integer(20)),
    ]);
    let bytes = dynamic_toml_to_binary(&rows, &integer_field).unwrap();
    assert_eq!(
        bytes,
        vec![2, 0, 0, 0, 1, 0, 0, 0, 10, 0, 0, 0, 2, 0, 0, 0, 20, 0, 0, 0,]
    );
    assert_eq!(dynamic_binary_to_toml(&bytes, &integer_field), Some(rows));

    let legacy_table = toml::Value::Table(toml::Table::from_iter([(
        "one".to_owned(),
        toml::Value::Integer(10),
    )]));
    assert_eq!(dynamic_toml_to_binary(&legacy_table, &string_field), None);
    let legacy_pairs = toml::Value::Array(vec![toml::Value::Array(vec![
        toml::Value::Integer(1),
        toml::Value::Integer(10),
    ])]);
    assert_eq!(dynamic_toml_to_binary(&legacy_pairs, &integer_field), None);
}

#[test]
fn string_dictionary_null_marker_key_round_trips_without_becoming_null() {
    let field = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_STRING,
        value_tag: DYNAMIC_TAG_BOOL,
        name: "Lookup".to_owned(),
        aliases: vec![],
    };
    let marker_entry = toml::Value::Array(vec![dictionary_row(
        toml::Value::String("__acacia_null".to_owned()),
        toml::Value::Boolean(true),
    )]);

    let bytes = dynamic_toml_to_binary(&marker_entry, &field).unwrap();
    assert_eq!(i32::from_le_bytes(bytes[..4].try_into().unwrap()), 1);
    assert_eq!(dynamic_binary_to_toml(&bytes, &field), Some(marker_entry));

    let rows = toml::Value::Array(vec![
        dictionary_row(
            toml::Value::String("__acacia_null".to_owned()),
            toml::Value::Boolean(true),
        ),
        dictionary_row(
            toml::Value::String("other".to_owned()),
            toml::Value::Boolean(false),
        ),
    ]);
    let bytes = dynamic_toml_to_binary(&rows, &field).unwrap();
    assert_eq!(i32::from_le_bytes(bytes[..4].try_into().unwrap()), 2);
}

#[test]
fn dictionary_duplicate_keys_keep_first_position_and_last_value() {
    let field = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_F32,
        value_tag: DYNAMIC_TAG_I32,
        name: "Lookup".to_owned(),
        aliases: vec![],
    };
    let rows = toml::Value::Array(vec![
        dictionary_row(toml::Value::Float(0.0), toml::Value::Integer(10)),
        dictionary_row(toml::Value::Float(-0.0), toml::Value::Integer(20)),
        dictionary_row(toml::Value::Float(1.0), toml::Value::Integer(30)),
    ]);
    let bytes = dynamic_toml_to_binary(&rows, &field).unwrap();
    assert_eq!(i32::from_le_bytes(bytes[..4].try_into().unwrap()), 2);
    assert_eq!(f32::from_le_bytes(bytes[4..8].try_into().unwrap()), 0.0);
    assert_eq!(i32::from_le_bytes(bytes[8..12].try_into().unwrap()), 20);

    let restored = dynamic_binary_to_toml(&bytes, &field).unwrap();
    let restored = restored.as_array().unwrap();
    assert_eq!(restored.len(), 2);
    assert_eq!(
        restored[0]
            .as_table()
            .and_then(|row| row.get("Value"))
            .and_then(toml::Value::as_integer),
        Some(20)
    );
}

#[test]
fn hash_set_null_empty_values_strings_and_references_round_trip() {
    let integer_field = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Set,
        element_tag: DYNAMIC_TAG_I32,
        key_tag: 0,
        value_tag: 0,
        name: "Values".to_owned(),
        aliases: vec![],
    };
    let empty = toml::Value::Array(Vec::new());
    assert_eq!(
        dynamic_toml_to_binary(&empty, &integer_field),
        Some(0i32.to_le_bytes().to_vec())
    );
    let null = dynamic_toml_to_binary(&null_toml_value(), &integer_field).unwrap();
    assert_eq!(null, (-1i32).to_le_bytes());
    assert!(is_null_toml_value(
        &dynamic_binary_to_toml(&null, &integer_field).unwrap()
    ));

    let string_field = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Set,
        element_tag: DYNAMIC_TAG_STRING,
        key_tag: 0,
        value_tag: 0,
        name: "Tags".to_owned(),
        aliases: vec![],
    };
    let strings = toml::Value::Array(vec![
        null_toml_value(),
        toml::Value::String(String::new()),
        toml::Value::String("alpha".to_owned()),
    ]);
    let bytes = dynamic_toml_to_binary(&strings, &string_field).unwrap();
    assert_eq!(dynamic_binary_to_toml(&bytes, &string_field), Some(strings));

    let reference_field = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Set,
        element_tag: FIELD_TAG_NODE_REF,
        key_tag: 0,
        value_tag: 0,
        name: "Nodes".to_owned(),
        aliases: vec![],
    };
    let id = uuid::Uuid::from_u128(0x0123_4567_89ab_cdef_0123_4567_89ab_cdef);
    let references = toml::Value::Array(vec![
        toml::Value::String(id.to_string()),
        toml::Value::String(String::new()),
    ]);
    let bytes = dynamic_toml_to_binary(&references, &reference_field).unwrap();
    assert_eq!(bytes.len(), 4 + 2 * 16);
    assert_eq!(
        dynamic_binary_to_toml(&bytes, &reference_field),
        Some(references)
    );

    let null_reference = toml::Value::Array(vec![null_toml_value()]);
    let bytes = dynamic_toml_to_binary(&null_reference, &reference_field).unwrap();
    assert_eq!(bytes, [1i32.to_le_bytes().as_slice(), &[0; 16]].concat());
}

#[test]
fn collection_toml_rejects_invalid_references_and_multichar_chars() {
    let reference_set = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Set,
        element_tag: FIELD_TAG_NODE_REF,
        key_tag: 0,
        value_tag: 0,
        name: "Nodes".to_owned(),
        aliases: vec![],
    };
    assert_eq!(
        dynamic_toml_to_binary(
            &toml::Value::Array(vec![toml::Value::String("not-a-uuid".to_owned())]),
            &reference_set,
        ),
        None
    );

    let reference_dictionary = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_STRING,
        value_tag: FIELD_TAG_NODE_REF,
        name: "NodesByName".to_owned(),
        aliases: vec![],
    };
    let invalid_dictionary = toml::Value::Array(vec![dictionary_row(
        toml::Value::String("target".to_owned()),
        toml::Value::String("not-a-uuid".to_owned()),
    )]);
    assert_eq!(
        dynamic_toml_to_binary(&invalid_dictionary, &reference_dictionary),
        None
    );

    let char_set = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Set,
        element_tag: DYNAMIC_TAG_CHAR,
        key_tag: 0,
        value_tag: 0,
        name: "Letters".to_owned(),
        aliases: vec![],
    };
    assert_eq!(
        dynamic_toml_to_binary(
            &toml::Value::Array(vec![toml::Value::String("ab".to_owned())]),
            &char_set,
        ),
        None
    );
}

#[test]
fn hash_set_duplicate_float_values_normalize_with_managed_equality() {
    let field = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Set,
        element_tag: DYNAMIC_TAG_F32,
        key_tag: 0,
        value_tag: 0,
        name: "Values".to_owned(),
        aliases: vec![],
    };
    let values = toml::Value::Array(vec![
        toml::Value::Float(0.0),
        toml::Value::Float(-0.0),
        toml::Value::Float(f64::NAN),
        toml::Value::Float(-f64::NAN),
    ]);
    let bytes = dynamic_toml_to_binary(&values, &field).unwrap();
    assert_eq!(i32::from_le_bytes(bytes[..4].try_into().unwrap()), 2);
    assert_eq!(
        dynamic_binary_to_toml(&bytes, &field)
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn dictionary_and_set_decoders_reject_malformed_payloads() {
    let dictionary = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_I32,
        value_tag: DYNAMIC_TAG_I32,
        name: "Lookup".to_owned(),
        aliases: vec![],
    };
    let set = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Set,
        element_tag: DYNAMIC_TAG_STRING,
        key_tag: 0,
        value_tag: 0,
        name: "Tags".to_owned(),
        aliases: vec![],
    };
    assert_eq!(
        dynamic_binary_to_toml(&(-2i32).to_le_bytes(), &dictionary),
        None
    );
    assert_eq!(dynamic_binary_to_toml(&[0, 0, 0, 0, 1], &dictionary), None);
    assert_eq!(
        dynamic_binary_to_toml(&[1, 0, 0, 0, 1, 0, 0], &dictionary),
        None
    );
    let mut null_with_trailing = (-1i32).to_le_bytes().to_vec();
    null_with_trailing.push(0);
    assert_eq!(dynamic_binary_to_toml(&null_with_trailing, &set), None);
    assert_eq!(
        dynamic_binary_to_toml(&[1, 0, 0, 0, 2, 0, 0, 0, b'a'], &set),
        None
    );
}

#[test]
fn dynamic_null_round_trip_uses_explicit_marker() {
    let field = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::List,
        element_tag: DYNAMIC_TAG_STRING,
        key_tag: 0,
        value_tag: 0,
        name: "Tags".to_owned(),
        aliases: vec![],
    };
    let value = null_toml_value();

    let bytes = dynamic_toml_to_binary(&value, &field).unwrap();
    let restored = dynamic_binary_to_toml(&bytes, &field).unwrap();

    assert!(is_null_toml_value(&restored));
}

#[test]
fn dynamic_scalar_string_wire_format_is_length_prefixed_utf8() {
    // The woven managed string accessors encode/decode this exact wire format
    // (a little-endian Int32 length prefix, -1 for null, then UTF-8 bytes) so a
    // string written through the woven setter at runtime and a string authored
    // in a .node TOML land as identical bytes in native DynamicScriptFields. This
    // pins that shape byte-for-byte; the string cutover adds a runtime change
    // stamp but leaves this serialized format unchanged, so existing .node files
    // still load.
    let field = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Scalar,
        element_tag: 0,
        key_tag: 0,
        value_tag: DYNAMIC_TAG_STRING,
        name: "Label".to_owned(),
        aliases: vec![],
    };

    let value = toml::Value::String("hello".to_owned());
    let bytes = dynamic_toml_to_binary(&value, &field).unwrap();
    assert_eq!(
        bytes,
        vec![5, 0, 0, 0, b'h', b'e', b'l', b'l', b'o'],
        "scalar string is a LE i32 length prefix followed by UTF-8 bytes"
    );
    let restored = dynamic_binary_to_toml(&bytes, &field).unwrap();
    assert_eq!(restored.as_str(), Some("hello"));

    // An authored empty string stays a present, zero-length value (prefix 0),
    // distinct from the null marker below.
    let empty = dynamic_toml_to_binary(&toml::Value::String(String::new()), &field).unwrap();
    assert_eq!(empty, vec![0, 0, 0, 0]);
    assert_eq!(
        dynamic_binary_to_toml(&empty, &field).unwrap().as_str(),
        Some("")
    );

    // Null is the -1 (0xFFFFFFFF LE) prefix, matching the managed encoder.
    let null_bytes = dynamic_toml_to_binary(&null_toml_value(), &field).unwrap();
    assert_eq!(null_bytes, vec![0xFF, 0xFF, 0xFF, 0xFF]);
    assert!(is_null_toml_value(
        &dynamic_binary_to_toml(&null_bytes, &field).unwrap()
    ));
}

#[test]
fn dynamic_int_array_wire_format_is_unchanged_and_additive() {
    // Adding the reference element tags (17/18) is additive: no existing element
    // encoding changed, so an `int[]` — the shape already found in shipped .node
    // files — still serializes to the exact same `[i32 count][i32 elem]…` bytes.
    // This byte-pins that existing arrays load unchanged after the cutover.
    let field = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Array,
        element_tag: DYNAMIC_TAG_I32,
        key_tag: 0,
        value_tag: 0,
        name: "Scores".to_owned(),
        aliases: vec![],
    };
    let value = toml::Value::Array(vec![toml::Value::Integer(7), toml::Value::Integer(8)]);

    let bytes = dynamic_toml_to_binary(&value, &field).unwrap();
    assert_eq!(
        bytes,
        vec![2, 0, 0, 0, 7, 0, 0, 0, 8, 0, 0, 0],
        "int[] is a LE i32 count followed by LE i32 elements, unchanged by the ref-tag addition"
    );
    let restored = dynamic_binary_to_toml(&bytes, &field).unwrap();
    assert_eq!(restored, value);
}

#[test]
fn dynamic_node_ref_array_round_trips_as_uuid_strings() {
    // A single-dimension array of node/component references serializes each
    // element as the same 16-byte UUID slot the fixed ref field uses, with an
    // empty string for the null (all-zero) element. Asset-ref element arrays share
    // this shape via FIELD_TAG_ASSET_REF.
    for element_tag in [FIELD_TAG_NODE_REF, FIELD_TAG_ASSET_REF] {
        let field = DynamicFieldEntry {
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
            kind: DynamicFieldKind::Array,
            element_tag,
            key_tag: 0,
            value_tag: 0,
            name: "Targets".to_owned(),
            aliases: vec![],
        };
        let a = uuid::Uuid::from_u128(0x0123_4567_89ab_cdef_0123_4567_89ab_cdef);
        let b = uuid::Uuid::from_u128(0xfeed_face_dead_beef_0000_1111_2222_3333);
        let value = toml::Value::Array(vec![
            toml::Value::String(a.to_string()),
            // An empty string is the null reference; it round-trips as all-zero.
            toml::Value::String(String::new()),
            toml::Value::String(b.to_string()),
        ]);

        let bytes = dynamic_toml_to_binary(&value, &field).unwrap();
        // Leading count then three fixed 16-byte slots.
        assert_eq!(bytes.len(), 4 + 3 * 16);
        assert_eq!(bytes[4..20], *a.as_bytes());
        assert_eq!(bytes[20..36], [0u8; 16]);
        assert_eq!(bytes[36..52], *b.as_bytes());

        let restored = dynamic_binary_to_toml(&bytes, &field).unwrap();
        assert_eq!(restored, value);
    }
}

#[test]
fn dynamic_u64_values_above_i64_max_round_trip_as_toml_strings() {
    let field = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Scalar,
        element_tag: 0,
        key_tag: 0,
        value_tag: DYNAMIC_TAG_U64,
        name: "Mask".to_owned(),
        aliases: vec![],
    };
    let original_value = i64::MAX as u64 + 42;
    let value = toml::Value::String(original_value.to_string());

    let bytes = dynamic_toml_to_binary(&value, &field).unwrap();
    let restored = dynamic_binary_to_toml(&bytes, &field).unwrap();
    let expected = original_value.to_string();

    assert_eq!(restored.as_str(), Some(expected.as_str()));
}

#[test]
fn round_trip_via_file() {
    let dir = std::env::temp_dir().join("acacia_field_map_test");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("field_map.bin");

    let entry = crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 42,
        layout_fingerprint: 0,
        type_aliases: vec![],
        blob_size: 4,
        blob_alignment: 4,
        fields: vec![FieldEntry {
            replication: Default::default(),
            type_tag: 1,
            ecs_offset: 0,
            name: "Score".to_owned(),
            aliases: vec![],
        }],
        dynamic_fields: Vec::new(),
        default_blob: vec![0; 4],
        dynamic_defaults: Vec::new(),
    })
    .expect("seal canonical v8 field-map fixture");
    let data = build_field_map_bin(std::slice::from_ref(&entry));
    std::fs::write(&path, &data).unwrap();

    let parsed = load_field_map(&path).unwrap();
    assert_eq!(parsed.script_types.len(), 1);
    assert_eq!(parsed.script_types[0], entry);

    let _ = std::fs::remove_dir_all(&dir);
}

/// Source-shape guard: the monolith must remain split into focused submodules
/// and the parent must stay a thin re-export entrypoint, not host the logic.
#[test]
fn field_map_module_is_split() {
    let parent = include_str!("../field_map.rs");
    assert!(parent.contains("mod types;"));
    assert!(parent.contains("mod container;"));
    assert!(parent.contains("mod fixed_blob;"));
    assert!(parent.contains("mod dynamic_field;"));
    assert!(parent.contains("mod array_element;"));
    assert!(parent.contains("mod cursor;"));
    assert!(parent.contains("mod resource;"));
    assert!(!parent.contains("pub fn parse_field_map"));
    assert!(!parent.contains("pub fn blob_to_toml"));
    assert!(!parent.contains("struct FieldMapResource"));
}

fn aggregate_layout() -> Vec<AggregateLeaf> {
    vec![
        AggregateLeaf {
            path: "Number".to_owned(),
            tag: DYNAMIC_TAG_I32,
            aliases: vec![],
        },
        AggregateLeaf {
            path: "Nested.Weight".to_owned(),
            tag: DYNAMIC_TAG_F32,
            aliases: vec![],
        },
        AggregateLeaf {
            path: "Nested.Target".to_owned(),
            tag: FIELD_TAG_NODE_REF,
            aliases: vec![],
        },
        AggregateLeaf {
            path: "Label".to_owned(),
            tag: DYNAMIC_TAG_STRING,
            aliases: vec![],
        },
    ]
}

fn aggregate_value(number: i64, weight: f64, target: &str, label: &str) -> toml::Value {
    toml::Value::Table(toml::Table::from_iter([
        ("Number".to_owned(), toml::Value::Integer(number)),
        ("Nested.Weight".to_owned(), toml::Value::Float(weight)),
        (
            "Nested.Target".to_owned(),
            toml::Value::String(target.to_owned()),
        ),
        ("Label".to_owned(), toml::Value::String(label.to_owned())),
    ]))
}

#[test]
fn field_map_v8_round_trips_aggregate_role_layouts_and_defaults() {
    let target = "12345678-1234-5678-9abc-def012345678";
    let field = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: vec![AggregateLeaf {
            path: "Code".to_owned(),
            tag: DYNAMIC_TAG_I32,
            aliases: vec![],
        }],
        value_layout: aggregate_layout(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_AGGREGATE,
        value_tag: DYNAMIC_TAG_AGGREGATE,
        name: "Lookup".to_owned(),
        aliases: vec![],
    };
    let defaults = serde_json::json!([[
        {"Code": 7},
        {
            "Number": 9,
            "Nested.Weight": -0.0,
            "Nested.Target": target,
            "Label": "ready"
        }
    ]]);

    let parsed = parse_field_map(&build_single_dynamic_field_map(&field, defaults)).unwrap();
    assert_eq!(parsed.script_types[0].dynamic_fields, vec![field.clone()]);
    let encoded = &parsed.script_types[0].dynamic_defaults[0].bytes;
    let restored = dynamic_binary_to_toml(encoded, &field).unwrap();
    let value = restored.as_array().unwrap()[0]
        .as_table()
        .unwrap()
        .get("Value")
        .unwrap()
        .as_table()
        .unwrap();
    assert_eq!(
        value.get("Number").and_then(toml::Value::as_integer),
        Some(9)
    );
    assert_eq!(
        value.get("Nested.Target").and_then(toml::Value::as_str),
        Some(target)
    );

    let weight_offset = 4 + 8 + 4 + 4;
    assert_eq!(
        u32::from_le_bytes(
            encoded[weight_offset..weight_offset + 4]
                .try_into()
                .unwrap()
        ),
        0,
        "aggregate JSON defaults canonicalize negative zero"
    );
}

#[test]
fn field_map_v8_rejects_malformed_aggregate_layout_contracts() {
    let leaf = AggregateLeaf {
        path: "Value".to_owned(),
        tag: DYNAMIC_TAG_I32,
        aliases: vec![],
    };
    let cases = [
        (
            DYNAMIC_TAG_AGGREGATE,
            Vec::new(),
            "requires a nonempty layout",
        ),
        (
            DYNAMIC_TAG_I32,
            vec![leaf.clone()],
            "requires an empty layout",
        ),
        (
            DYNAMIC_TAG_AGGREGATE,
            vec![AggregateLeaf {
                path: "".to_owned(),
                tag: DYNAMIC_TAG_I32,
                aliases: vec![],
            }],
            "invalid canonical path",
        ),
        (
            DYNAMIC_TAG_AGGREGATE,
            vec![leaf.clone(), leaf.clone()],
            "claimed more than once",
        ),
        (
            DYNAMIC_TAG_AGGREGATE,
            vec![AggregateLeaf {
                path: "Nested".to_owned(),
                tag: DYNAMIC_TAG_AGGREGATE,
                aliases: vec![],
            }],
            "unsupported scalar tag 19",
        ),
        (
            DYNAMIC_TAG_AGGREGATE,
            vec![
                AggregateLeaf {
                    path: "Nested".to_owned(),
                    tag: DYNAMIC_TAG_I32,
                    aliases: vec![],
                },
                AggregateLeaf {
                    path: "Nested.Value".to_owned(),
                    tag: DYNAMIC_TAG_F32,
                    aliases: vec![],
                },
            ],
            "prefix collision",
        ),
    ];

    for (tag, value_layout, expected) in cases {
        let field = DynamicFieldEntry {
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout,
            kind: DynamicFieldKind::Scalar,
            element_tag: 0,
            key_tag: 0,
            value_tag: tag,
            name: "Aggregate".to_owned(),
            aliases: vec![],
        };
        let error = parse_field_map(&build_single_dynamic_field_map(
            &field,
            serde_json::json!({}),
        ))
        .unwrap_err();
        assert!(
            error.to_string().contains(expected),
            "unexpected error: {error}"
        );
    }
}

#[test]
fn aggregate_toml_accepts_nested_tables_and_emits_canonical_dotted_tables() {
    let field = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: aggregate_layout(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::List,
        element_tag: DYNAMIC_TAG_AGGREGATE,
        key_tag: 0,
        value_tag: 0,
        name: "Values".to_owned(),
        aliases: vec![],
    };
    let target = "12345678-1234-5678-9abc-def012345678";
    let nested = toml::Value::Table(toml::Table::from_iter([
        ("Number".to_owned(), toml::Value::Integer(5)),
        (
            "Nested".to_owned(),
            toml::Value::Table(toml::Table::from_iter([
                ("Weight".to_owned(), toml::Value::Float(2.5)),
                ("Target".to_owned(), toml::Value::String(target.to_owned())),
            ])),
        ),
        ("Label".to_owned(), toml::Value::String("ok".to_owned())),
    ]));
    let authored = toml::Value::Array(vec![nested]);
    let bytes = dynamic_toml_to_binary(&authored, &field).unwrap();
    assert_eq!(
        dynamic_binary_to_toml(&bytes, &field),
        Some(toml::Value::Array(vec![aggregate_value(
            5, 2.5, target, "ok"
        )]))
    );

    let missing = toml::Value::Array(vec![toml::Value::Table(toml::Table::new())]);
    assert_eq!(dynamic_toml_to_binary(&missing, &field), None);
    let mut trailing = bytes.clone();
    trailing.push(0);
    assert_eq!(dynamic_binary_to_toml(&trailing, &field), None);
    let mut wrong_body_len = bytes;
    wrong_body_len[4..8].copy_from_slice(&1i32.to_le_bytes());
    assert_eq!(dynamic_binary_to_toml(&wrong_body_len, &field), None);
}

#[test]
fn aggregate_hash_normalization_canonicalizes_float_zero_and_nan() {
    let field = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: vec![AggregateLeaf {
            path: "Value".to_owned(),
            tag: DYNAMIC_TAG_F32,
            aliases: vec![],
        }],
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Set,
        element_tag: DYNAMIC_TAG_AGGREGATE,
        key_tag: 0,
        value_tag: 0,
        name: "Values".to_owned(),
        aliases: vec![],
    };
    let aggregate = |value| {
        toml::Value::Table(toml::Table::from_iter([(
            "Value".to_owned(),
            toml::Value::Float(value),
        )]))
    };
    let values = toml::Value::Array(vec![
        aggregate(0.0),
        aggregate(-0.0),
        aggregate(f64::from(f32::from_bits(0x7fc0_0001))),
        aggregate(f64::from(f32::from_bits(0x7fc0_1234))),
    ]);
    let bytes = dynamic_toml_to_binary(&values, &field).unwrap();
    assert_eq!(i32::from_le_bytes(bytes[..4].try_into().unwrap()), 2);
    assert_eq!(
        dynamic_binary_to_toml(&bytes, &field)
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn aggregate_wire_validation_rejects_noncanonical_and_malformed_leaves() {
    let layout = vec![
        AggregateLeaf {
            path: "Number".to_owned(),
            tag: DYNAMIC_TAG_F32,
            aliases: vec![],
        },
        AggregateLeaf {
            path: "Enabled".to_owned(),
            tag: DYNAMIC_TAG_BOOL,
            aliases: vec![],
        },
        AggregateLeaf {
            path: "Label".to_owned(),
            tag: DYNAMIC_TAG_STRING,
            aliases: vec![],
        },
        AggregateLeaf {
            path: "CodeUnit".to_owned(),
            tag: DYNAMIC_TAG_CHAR,
            aliases: vec![],
        },
    ];
    let aggregate = |float_bits: u32, boolean: u8, string_length: i32, text: &[u8]| {
        let mut body = float_bits.to_le_bytes().to_vec();
        body.push(boolean);
        body.extend_from_slice(&string_length.to_le_bytes());
        body.extend_from_slice(text);
        body.extend_from_slice(&0xd83du16.to_le_bytes());
        let mut payload = (body.len() as i32).to_le_bytes().to_vec();
        payload.extend_from_slice(&body);
        payload
    };

    let canonical = aggregate(0x7fc0_0000, 1, 2, b"ok");
    assert!(validate_dynamic_role_payload(
        &canonical,
        DYNAMIC_TAG_AGGREGATE,
        &layout
    ));
    assert!(!validate_dynamic_role_payload(
        &aggregate((-0.0f32).to_bits(), 1, 2, b"ok"),
        DYNAMIC_TAG_AGGREGATE,
        &layout
    ));
    assert!(!validate_dynamic_role_payload(
        &aggregate(0x7fc0_1234, 1, 2, b"ok"),
        DYNAMIC_TAG_AGGREGATE,
        &layout
    ));
    assert!(!validate_dynamic_role_payload(
        &aggregate(0, 2, 2, b"ok"),
        DYNAMIC_TAG_AGGREGATE,
        &layout
    ));
    assert!(!validate_dynamic_role_payload(
        &aggregate(0, 1, -2, b""),
        DYNAMIC_TAG_AGGREGATE,
        &layout
    ));
    assert!(!validate_dynamic_role_payload(
        &aggregate(0, 1, 2, &[0xc3, 0x28]),
        DYNAMIC_TAG_AGGREGATE,
        &layout
    ));

    let field = DynamicFieldEntry {
        replication: Default::default(),
        kind: DynamicFieldKind::Array,
        element_tag: DYNAMIC_TAG_AGGREGATE,
        key_tag: 0,
        value_tag: 0,
        name: "Values".to_owned(),
        aliases: vec![],
        element_layout: layout.clone(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let mut array = 1i32.to_le_bytes().to_vec();
    array.extend_from_slice(&canonical);
    assert!(validate_dynamic_field_payload(&array, &field));
    assert_eq!(
        dynamic_binary_to_toml(&array, &field)
            .unwrap()
            .as_array()
            .unwrap()[0]
            .as_table()
            .unwrap()["CodeUnit"]
            .as_integer(),
        Some(0xd83d),
        "C# char is a raw UTF-16 code unit, including lone surrogates"
    );

    let mut trailing = array;
    trailing.push(0);
    assert!(!validate_dynamic_field_payload(&trailing, &field));
}

#[test]
fn fixed_aggregate_leaves_accept_authored_nested_tables() {
    let fields = vec![FieldEntry {
        replication: Default::default(),
        type_tag: DYNAMIC_TAG_I32,
        ecs_offset: 0,
        name: "Stats.Nested.Count".to_owned(),
        aliases: vec![],
    }];
    let authored: toml::Table = toml::from_str(
        r#"
[Stats.Nested]
Count = 42
"#,
    )
    .unwrap();
    let blob = toml_to_blob(&authored, &fields, 4);
    assert_eq!(i32::from_le_bytes(blob.try_into().unwrap()), 42);

    let mut strict_blob = vec![0; 4];
    try_apply_toml_to_blob(&authored, &fields, &mut strict_blob).unwrap();
    assert_eq!(i32::from_le_bytes(strict_blob.try_into().unwrap()), 42);
}

#[test]
fn aggregate_node_refs_remap_in_dictionary_keys_and_values() {
    let old = "12345678-1234-5678-9abc-def012345678";
    let new = "87654321-4321-8765-cba9-876543210fed";
    let layout = vec![AggregateLeaf {
        path: "Nested.Target".to_owned(),
        tag: FIELD_TAG_NODE_REF,
        aliases: vec![],
    }];
    let field = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: layout.clone(),
        value_layout: layout,
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_AGGREGATE,
        value_tag: DYNAMIC_TAG_AGGREGATE,
        name: "Lookup".to_owned(),
        aliases: vec![],
    };
    let role = || {
        toml::Value::Table(toml::Table::from_iter([(
            "Nested.Target".to_owned(),
            toml::Value::String(old.to_owned()),
        )]))
    };
    let mut value = toml::Value::Array(vec![dictionary_row(role(), role())]);
    remap_dynamic_node_refs(&mut value, &field, |stored| {
        (stored == old).then(|| new.to_owned())
    });
    let row = value.as_array().unwrap()[0].as_table().unwrap();
    for role_name in ["Key", "Value"] {
        assert_eq!(
            row.get(role_name)
                .unwrap()
                .as_table()
                .unwrap()
                .get("Nested.Target")
                .and_then(toml::Value::as_str),
            Some(new)
        );
    }

    let mut positional = toml::Value::Array(vec![toml::Value::Array(vec![role(), role()])]);
    remap_dynamic_node_refs(&mut positional, &field, |stored| {
        (stored == old).then(|| new.to_owned())
    });
    for role in positional.as_array().unwrap()[0].as_array().unwrap() {
        assert_eq!(
            role.as_table()
                .unwrap()
                .get("Nested.Target")
                .and_then(toml::Value::as_str),
            Some(new)
        );
    }

    let direct_field = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_STRING,
        value_tag: FIELD_TAG_NODE_REF,
        name: "Direct".to_owned(),
        aliases: vec![],
    };
    let mut string_keyed = toml::Value::Table(toml::Table::from_iter([(
        "target".to_owned(),
        toml::Value::String(old.to_owned()),
    )]));
    remap_dynamic_node_refs(&mut string_keyed, &direct_field, |stored| {
        (stored == old).then(|| new.to_owned())
    });
    assert_eq!(
        string_keyed
            .as_table()
            .unwrap()
            .get("target")
            .and_then(toml::Value::as_str),
        Some(new)
    );
}

#[test]
fn field_map_instances_have_process_unique_identities() {
    let first = FieldMapResource::new();
    let second = FieldMapResource::new();

    assert_ne!(first.instance_id(), 0);
    assert_ne!(first.instance_id(), second.instance_id());
}
