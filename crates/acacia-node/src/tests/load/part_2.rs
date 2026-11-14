#[cfg(not(feature = "managed-scripting"))]
#[test]
fn scripting_off_rejects_reference_tables_instead_of_dropping_them() {
    let mut world = setup_world();
    let error = load_node(
        &mut world,
        &setup_registry(),
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "References"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Root"
order = 0
dimension = "general"

[node.refs.1]
type_id = "1"
fixed = []
"#,
    )
    .unwrap_err();
    assert!(matches!(error, NodeError::ReferenceTable { .. }));
    assert!(world.lookup_by_id(Uuid::from_u128(0x10)).is_none());
}

#[cfg(feature = "managed-scripting")]
const SERIALIZED_REFERENCE_ROOT_SCRIPT: &str = "Game.ReferenceRoot";
#[cfg(feature = "managed-scripting")]
const SERIALIZED_REFERENCE_ROOT_SCRIPT_TYPE: u64 = 0xa102;

#[cfg(feature = "managed-scripting")]
fn serialized_reference_field_map() -> acacia_scripting_core::field_map::FieldMapResource {
    use acacia_scripting_core::field_map::{
        seal_field_map_metadata_layout_fingerprints, FieldBlobEntry, FieldEntry, FieldMapMetadata,
        FieldMapResource, ReferenceBinding, ReferenceContract, ReferenceContractId,
        ReferenceFieldRole, ReferenceImplementer, ReferenceTypeEntry, SerializedTypeOwnerKind,
        FIELD_TAG_REFERENCE_RID,
    };

    const TYPE_ID: u64 = 0xa100;
    let mut field_map = FieldMapResource::from_metadata(
        seal_field_map_metadata_layout_fingerprints(FieldMapMetadata {
            script_types: vec![FieldBlobEntry {
                network_schema_id: 0,
                type_id: SERIALIZED_REFERENCE_ROOT_SCRIPT_TYPE,
                layout_fingerprint: 0,
                blob_size: 8,
                blob_alignment: 8,
                fields: vec![FieldEntry { former_names: Vec::new(),
                    replication: Default::default(),
                    type_tag: FIELD_TAG_REFERENCE_RID,
                    ecs_offset: 0,
                    name: "Root".to_string(),
                }],
                dynamic_fields: Vec::new(),
                default_blob: vec![0; 8],
                dynamic_defaults: Vec::new(),
            }],
            reference_types: vec![ReferenceTypeEntry {
                full_name: "Game.Link".to_string(),
                factory_eligible: true,
                field_blob: FieldBlobEntry {
                    network_schema_id: 0,
                    type_id: TYPE_ID,
                    layout_fingerprint: 0,
                    blob_size: 8,
                    blob_alignment: 8,
                    fields: vec![FieldEntry { former_names: Vec::new(),
                        replication: Default::default(),
                        type_tag: FIELD_TAG_REFERENCE_RID,
                        ecs_offset: 0,
                        name: "Next".to_string(),
                    }],
                    dynamic_fields: Vec::new(),
                    default_blob: vec![0; 8],
                    dynamic_defaults: Vec::new(),
                },
            }],
            reference_contracts: vec![ReferenceContract {
                declared_type: "Game.Link".to_string(),
                implementers: vec![ReferenceImplementer {
                    full_name: "Game.Link".to_string(),
                    type_id: TYPE_ID,
                }],
            }],
            reference_bindings: vec![
                ReferenceBinding {
                    owner_kind: SerializedTypeOwnerKind::Reference,
                    owner_type_id: TYPE_ID,
                    field_name: "Next".to_string(),
                    role: ReferenceFieldRole::Fixed,
                    contract_id: ReferenceContractId(0),
                },
                ReferenceBinding {
                    owner_kind: SerializedTypeOwnerKind::Script,
                    owner_type_id: SERIALIZED_REFERENCE_ROOT_SCRIPT_TYPE,
                    field_name: "Root".to_string(),
                    role: ReferenceFieldRole::Fixed,
                    contract_id: ReferenceContractId(0),
                },
            ],
        })
        .unwrap(),
    );
    field_map.register_name(
        SERIALIZED_REFERENCE_ROOT_SCRIPT.to_string(),
        SERIALIZED_REFERENCE_ROOT_SCRIPT_TYPE,
    );
    field_map
}

#[cfg(feature = "managed-scripting")]
fn reference_node_toml(refs: &str) -> String {
    format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "References"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Root"
order = 0
dimension = "general"

[node.scripts."Game.ReferenceRoot"]
Root = 1

{refs}
"#
    )
}

#[cfg(feature = "managed-scripting")]
const SURVIVING_REFERENCE_TYPE: u64 = 0xa200;
#[cfg(feature = "managed-scripting")]
const OTHER_REFERENCE_TYPE: u64 = 0xa300;
#[cfg(feature = "managed-scripting")]
const MISSING_REFERENCE_TYPE: u64 = 0xbeef;
#[cfg(feature = "managed-scripting")]
const SECOND_MISSING_REFERENCE_TYPE: u64 = 0xbef0;
#[cfg(feature = "managed-scripting")]
const REFERENCE_SCRIPT_TYPE: u64 = 0x3b05_464c_d96e_ae90;
#[cfg(feature = "managed-scripting")]
const REFERENCE_SCRIPT_NAME: &str = "Game.ReferenceHolder";

#[cfg(feature = "managed-scripting")]
fn missing_type_reference_field_map() -> acacia_scripting_core::field_map::FieldMapResource {
    reference_holder_field_map(missing_type_reference_metadata())
}

#[cfg(feature = "managed-scripting")]
fn reference_holder_field_map(
    metadata: acacia_scripting_core::field_map::FieldMapMetadata,
) -> acacia_scripting_core::field_map::FieldMapResource {
    let mut field_map = acacia_scripting_core::field_map::FieldMapResource::from_metadata(
        acacia_scripting_core::field_map::seal_field_map_metadata_layout_fingerprints(metadata)
            .unwrap(),
    );
    field_map.register_name(REFERENCE_SCRIPT_NAME.to_string(), REFERENCE_SCRIPT_TYPE);
    field_map
}

#[cfg(feature = "managed-scripting")]
fn missing_type_reference_metadata() -> acacia_scripting_core::field_map::FieldMapMetadata {
    use acacia_scripting_core::field_map::{
        AggregateLeaf, DynamicFieldDefault, DynamicFieldEntry, DynamicFieldKind,
        DynamicReferenceRole, FieldBlobEntry, FieldEntry, FieldMapMetadata, ReferenceBinding,
        ReferenceContract, ReferenceContractId, ReferenceFieldRole, ReferenceImplementer,
        ReferenceTypeEntry, SerializedTypeOwnerKind, DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_I32,
        FIELD_TAG_REFERENCE_RID,
    };

    let aggregate_layout = vec![
        AggregateLeaf {
            path: "Target".to_string(),
            tag: FIELD_TAG_REFERENCE_RID,
            former_names: Vec::new(),
        },
        AggregateLeaf {
            path: "Marker".to_string(),
            tag: DYNAMIC_TAG_I32,
            former_names: Vec::new(),
        },
    ];
    let array = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::Array,
        element_tag: FIELD_TAG_REFERENCE_RID,
        key_tag: 0,
        value_tag: 0,
        name: "Array".to_string(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let list = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::List,
        element_tag: DYNAMIC_TAG_AGGREGATE,
        key_tag: 0,
        value_tag: 0,
        name: "List".to_string(),
        element_layout: aggregate_layout.clone(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let lookup = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_I32,
        value_tag: FIELD_TAG_REFERENCE_RID,
        name: "Lookup".to_string(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let set = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::Set,
        element_tag: DYNAMIC_TAG_AGGREGATE,
        key_tag: 0,
        value_tag: 0,
        name: "Set".to_string(),
        element_layout: aggregate_layout.clone(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let targets = DynamicFieldEntry {
        replication: Default::default(),
        name: "Targets".to_string(),
        ..array.clone()
    };
    let aggregate_set = DynamicFieldEntry {
        replication: Default::default(),
        name: "AggregateSet".to_string(),
        ..set.clone()
    };
    let empty = 0i32.to_le_bytes().to_vec();
    let dynamic_defaults = |fields: &[DynamicFieldEntry]| {
        fields
            .iter()
            .map(|field| DynamicFieldDefault {
                name: field.name.clone(),
                bytes: empty.clone(),
            })
            .collect::<Vec<_>>()
    };
    let reference_dynamic = vec![array, list, lookup, set];
    let script_dynamic = vec![aggregate_set, targets];
    FieldMapMetadata {
        script_types: vec![FieldBlobEntry {
            network_schema_id: 0,
            type_id: REFERENCE_SCRIPT_TYPE,
            layout_fingerprint: 0,
            blob_size: 8,
            blob_alignment: 8,
            fields: vec![FieldEntry { former_names: Vec::new(),
                replication: Default::default(),
                type_tag: FIELD_TAG_REFERENCE_RID,
                ecs_offset: 0,
                name: "Root".to_string(),
            }],
            dynamic_fields: script_dynamic.clone(),
            default_blob: vec![0; 8],
            dynamic_defaults: dynamic_defaults(&script_dynamic),
        }],
        reference_types: vec![
            ReferenceTypeEntry {
                full_name: "Game.SurvivingReference".to_string(),
                factory_eligible: true,
                field_blob: FieldBlobEntry {
                    network_schema_id: 0,
                    type_id: SURVIVING_REFERENCE_TYPE,
                    layout_fingerprint: 0,
                    blob_size: 8,
                    blob_alignment: 8,
                    fields: vec![FieldEntry { former_names: Vec::new(),
                        replication: Default::default(),
                        type_tag: FIELD_TAG_REFERENCE_RID,
                        ecs_offset: 0,
                        name: "Next".to_string(),
                    }],
                    dynamic_fields: reference_dynamic.clone(),
                    default_blob: vec![0; 8],
                    dynamic_defaults: dynamic_defaults(&reference_dynamic),
                },
            },
            ReferenceTypeEntry {
                full_name: "Game.OtherReference".to_string(),
                factory_eligible: true,
                field_blob: FieldBlobEntry {
                    network_schema_id: 0,
                    type_id: OTHER_REFERENCE_TYPE,
                    layout_fingerprint: 0,
                    blob_size: 8,
                    blob_alignment: 8,
                    fields: vec![FieldEntry { former_names: Vec::new(),
                        replication: Default::default(),
                        type_tag: FIELD_TAG_REFERENCE_RID,
                        ecs_offset: 0,
                        name: "Next".to_string(),
                    }],
                    dynamic_fields: Vec::new(),
                    default_blob: vec![0; 8],
                    dynamic_defaults: Vec::new(),
                },
            },
        ],
        reference_contracts: vec![
            ReferenceContract {
                declared_type: "Game.SurvivingReference".to_string(),
                implementers: vec![ReferenceImplementer {
                    full_name: "Game.SurvivingReference".to_string(),
                    type_id: SURVIVING_REFERENCE_TYPE,
                }],
            },
            ReferenceContract {
                declared_type: "Game.OtherReference".to_string(),
                implementers: vec![ReferenceImplementer {
                    full_name: "Game.OtherReference".to_string(),
                    type_id: OTHER_REFERENCE_TYPE,
                }],
            },
        ],
        reference_bindings: vec![
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Reference,
                owner_type_id: SURVIVING_REFERENCE_TYPE,
                field_name: "Next".to_string(),
                role: ReferenceFieldRole::Fixed,
                contract_id: ReferenceContractId(0),
            },
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Reference,
                owner_type_id: SURVIVING_REFERENCE_TYPE,
                field_name: "Array".to_string(),
                role: ReferenceFieldRole::Dynamic {
                    role: DynamicReferenceRole::Element,
                    aggregate_path: None,
                },
                contract_id: ReferenceContractId(0),
            },
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Reference,
                owner_type_id: SURVIVING_REFERENCE_TYPE,
                field_name: "List".to_string(),
                role: ReferenceFieldRole::Dynamic {
                    role: DynamicReferenceRole::Element,
                    aggregate_path: Some("Target".to_string()),
                },
                contract_id: ReferenceContractId(0),
            },
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Reference,
                owner_type_id: SURVIVING_REFERENCE_TYPE,
                field_name: "Lookup".to_string(),
                role: ReferenceFieldRole::Dynamic {
                    role: DynamicReferenceRole::Value,
                    aggregate_path: None,
                },
                contract_id: ReferenceContractId(0),
            },
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Reference,
                owner_type_id: SURVIVING_REFERENCE_TYPE,
                field_name: "Set".to_string(),
                role: ReferenceFieldRole::Dynamic {
                    role: DynamicReferenceRole::Element,
                    aggregate_path: Some("Target".to_string()),
                },
                contract_id: ReferenceContractId(0),
            },
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Script,
                owner_type_id: REFERENCE_SCRIPT_TYPE,
                field_name: "Root".to_string(),
                role: ReferenceFieldRole::Fixed,
                contract_id: ReferenceContractId(0),
            },
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Script,
                owner_type_id: REFERENCE_SCRIPT_TYPE,
                field_name: "AggregateSet".to_string(),
                role: ReferenceFieldRole::Dynamic {
                    role: DynamicReferenceRole::Element,
                    aggregate_path: Some("Target".to_string()),
                },
                contract_id: ReferenceContractId(0),
            },
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Script,
                owner_type_id: REFERENCE_SCRIPT_TYPE,
                field_name: "Targets".to_string(),
                role: ReferenceFieldRole::Dynamic {
                    role: DynamicReferenceRole::Element,
                    aggregate_path: None,
                },
                contract_id: ReferenceContractId(0),
            },
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Reference,
                owner_type_id: OTHER_REFERENCE_TYPE,
                field_name: "Next".to_string(),
                role: ReferenceFieldRole::Fixed,
                contract_id: ReferenceContractId(1),
            },
        ],
    }
}

#[cfg(feature = "managed-scripting")]
fn install_script_field_map(
    world: &mut World,
    field_map: acacia_scripting_core::field_map::FieldMapResource,
) {
    let mut reference_fields = acacia_scripting_core::ScriptReferenceFieldRegistry::new();
    acacia_scripting_core::field_map::replace_script_reference_fields(
        &mut reference_fields,
        None,
        &field_map,
    )
    .unwrap();
    world.insert_resource(reference_fields);
    world.insert_resource(field_map);
}

#[cfg(feature = "managed-scripting")]
fn rid_collection(targets: &[u64]) -> Vec<u8> {
    let mut bytes = i32::try_from(targets.len()).unwrap().to_le_bytes().to_vec();
    for target in targets {
        bytes.extend_from_slice(&target.to_le_bytes());
    }
    bytes
}

#[cfg(feature = "managed-scripting")]
fn aggregate_collection(targets: &[u64], marker: i32) -> Vec<u8> {
    let mut bytes = i32::try_from(targets.len()).unwrap().to_le_bytes().to_vec();
    for target in targets {
        bytes.extend_from_slice(&12i32.to_le_bytes());
        bytes.extend_from_slice(&target.to_le_bytes());
        bytes.extend_from_slice(&marker.to_le_bytes());
    }
    bytes
}

#[cfg(feature = "managed-scripting")]
fn rid_dictionary(entries: &[(i32, u64)]) -> Vec<u8> {
    let mut bytes = i32::try_from(entries.len()).unwrap().to_le_bytes().to_vec();
    for (key, target) in entries {
        bytes.extend_from_slice(&key.to_le_bytes());
        bytes.extend_from_slice(&target.to_le_bytes());
    }
    bytes
}

#[cfg(feature = "managed-scripting")]
fn surviving_reference_entry(
    type_id: u64,
    next: u64,
    array: &[u64],
    list: &[u64],
    lookup: &[(i32, u64)],
    set: &[u64],
) -> crate::file::SerializedReferenceEntry {
    let mut dynamic = alloc::collections::BTreeMap::new();
    dynamic.insert("Array".to_string(), rid_collection(array));
    dynamic.insert("List".to_string(), aggregate_collection(list, 7));
    dynamic.insert("Lookup".to_string(), rid_dictionary(lookup));
    dynamic.insert("Set".to_string(), aggregate_collection(set, 7));
    crate::file::SerializedReferenceEntry::new(type_id, next.to_le_bytes().to_vec(), dynamic)
        .unwrap()
}

#[cfg(feature = "managed-scripting")]
fn reference_script_table() -> acacia_binary::Table {
    let aggregate = |target| {
        let mut value = acacia_binary::Table::new();
        value.insert("Target".to_string(), acacia_binary::Value::Integer(target));
        value.insert("Marker".to_string(), acacia_binary::Value::Integer(7));
        acacia_binary::Value::Table(value)
    };
    let mut table = acacia_binary::Table::new();
    table.insert("Root".to_string(), acacia_binary::Value::Integer(2));
    table.insert(
        "Targets".to_string(),
        acacia_binary::Value::Array(vec![acacia_binary::Value::Integer(2), acacia_binary::Value::Integer(4)]),
    );
    table.insert(
        "AggregateSet".to_string(),
        acacia_binary::Value::Array(vec![aggregate(2), aggregate(3)]),
    );
    table
}

#[cfg(feature = "managed-scripting")]
fn missing_type_node_file() -> crate::file::NodeFile {
    let mut refs = crate::file::SerializedReferenceTable::new();
    refs.insert(
        1,
        surviving_reference_entry(
            SURVIVING_REFERENCE_TYPE,
            2,
            &[2, 4],
            &[4],
            &[(9, 3)],
            &[2, 3],
        ),
    )
    .unwrap();
    refs.insert(
        2,
        crate::file::SerializedReferenceEntry::new(
            MISSING_REFERENCE_TYPE,
            vec![0xff],
            alloc::collections::BTreeMap::new(),
        )
        .unwrap(),
    )
    .unwrap();
    refs.insert(
        3,
        crate::file::SerializedReferenceEntry::new(
            SECOND_MISSING_REFERENCE_TYPE,
            Vec::new(),
            alloc::collections::BTreeMap::new(),
        )
        .unwrap(),
    )
    .unwrap();
    refs.insert(
        4,
        surviving_reference_entry(SURVIVING_REFERENCE_TYPE, 1, &[], &[], &[], &[]),
    )
    .unwrap();
    let mut scripts = acacia_binary::Table::new();
    scripts.insert(
        REFERENCE_SCRIPT_NAME.to_string(),
        acacia_binary::Value::Table(reference_script_table()),
    );
    crate::file::NodeFile {
        header: crate::file::NodeHeader {
            id: Uuid::from_u128(1),
            name: "Missing reference types".to_string(),
            format_version: 1,
            settings: crate::file::NodeSettings::default(),
        },
        nodes: vec![crate::file::NodeData {
            id: Uuid::from_u128(0x10),
            name: "Root".into(),
            order: 0,
            parent: None,
            dimension: Some("general".into()),
            #[cfg(feature = "dimension-3d")]
            transform_3d: None,
            #[cfg(feature = "dimension-2d")]
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts,
            refs,
            instance: None,
            overrides: None,
        }],
    }
}

#[cfg(feature = "managed-scripting")]
fn valid_reference_node_file() -> crate::file::NodeFile {
    let mut file = missing_type_node_file();
    let node = &mut file.nodes[0];
    let mut refs = crate::file::SerializedReferenceTable::new();
    refs.insert(
        1,
        surviving_reference_entry(
            SURVIVING_REFERENCE_TYPE,
            4,
            &[4],
            &[4],
            &[(9, 4)],
            &[4],
        ),
    )
    .unwrap();
    refs.insert(
        4,
        surviving_reference_entry(SURVIVING_REFERENCE_TYPE, 1, &[], &[], &[], &[]),
    )
    .unwrap();
    node.refs = refs;

    let aggregate = |target| {
        let mut value = acacia_binary::Table::new();
        value.insert(
            "Target".to_string(),
            acacia_binary::Value::Integer(target),
        );
        value.insert("Marker".to_string(), acacia_binary::Value::Integer(7));
        acacia_binary::Value::Table(value)
    };
    let mut script = acacia_binary::Table::new();
    script.insert("Root".to_string(), acacia_binary::Value::Integer(1));
    script.insert(
        "Targets".to_string(),
        acacia_binary::Value::Array(vec![
            acacia_binary::Value::Integer(1),
            acacia_binary::Value::Integer(4),
        ]),
    );
    script.insert(
        "AggregateSet".to_string(),
        acacia_binary::Value::Array(vec![aggregate(1), aggregate(4)]),
    );
    node.scripts.insert(
        REFERENCE_SCRIPT_NAME.to_string(),
        acacia_binary::Value::Table(script),
    );
    file
}
