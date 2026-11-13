use super::*;

pub(super) fn direct_reference_contract() -> ReferenceContract {
    let names = ["Game.EnemyTarget", "Game.FriendlyTarget"];
    ReferenceContract {
        declared_type: "Game.ITarget".to_string(),
        implementers: names
            .into_iter()
            .map(|full_name| ReferenceImplementer {
                full_name: full_name.to_string(),
                type_id: xxhash_rust::xxh64::xxh64(full_name.as_bytes(), 0),
            })
            .collect(),
    }
}

pub(super) fn direct_field_map_contract() -> FieldMapReferenceContract {
    let contract = direct_reference_contract();
    FieldMapReferenceContract {
        declared_type: contract.declared_type,
        implementers: contract
            .implementers
            .into_iter()
            .map(|implementer| FieldMapReferenceImplementer {
                full_name: implementer.full_name,
                type_id: implementer.type_id,
            })
            .collect(),
    }
}

pub(super) fn direct_dynamic_field(
    name: &str,
    kind: DynamicFieldKind,
    element_tag: u8,
    key_tag: u8,
    value_tag: u8,
    element_layout: Vec<AggregateLeaf>,
) -> DynamicFieldEntry {
    DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        kind,
        element_tag,
        key_tag,
        value_tag,
        name: name.to_string(),
        element_layout,
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    }
}

pub(super) fn direct_dynamic_default(
    field: &DynamicFieldEntry,
    value: acacia_binary::Value,
) -> DynamicFieldDefault {
    DynamicFieldDefault {
        name: field.name.clone(),
        bytes: dynamic_value_to_binary(&value, field).expect("valid test dynamic default"),
    }
}

pub(super) fn direct_reference_type_entry(full_name: &str, marker: u8) -> ReferenceTypeEntry {
    let label = direct_dynamic_field(
        "Label",
        DynamicFieldKind::Scalar,
        0,
        0,
        DYNAMIC_TAG_U8,
        Vec::new(),
    );
    let values = direct_dynamic_field(
        "Values",
        DynamicFieldKind::Array,
        DYNAMIC_TAG_U8,
        0,
        0,
        Vec::new(),
    );
    let mut default_blob = vec![0; 16];
    default_blob[0] = marker;
    default_blob[1] = marker + 1;
    ReferenceTypeEntry {
        full_name: full_name.to_string(),
        factory_eligible: true,
        field_blob: FieldBlobEntry {
            network_schema_id: 0,
            type_id: xxhash_rust::xxh64::xxh64(full_name.as_bytes(), 0),
            layout_fingerprint: 0,
            blob_size: 16,
            blob_alignment: 8,
            fields: vec![
                FieldEntry {
                    former_names: Vec::new(),
                    replication: Default::default(),
                    type_tag: DYNAMIC_TAG_U8,
                    ecs_offset: 0,
                    name: "First".to_string(),
                },
                FieldEntry {
                    former_names: Vec::new(),
                    replication: Default::default(),
                    type_tag: DYNAMIC_TAG_U8,
                    ecs_offset: 1,
                    name: "Second".to_string(),
                },
                FieldEntry {
                    former_names: Vec::new(),
                    replication: Default::default(),
                    type_tag: FIELD_TAG_REFERENCE_RID,
                    ecs_offset: 8,
                    name: "Next".to_string(),
                },
            ],
            dynamic_fields: vec![label.clone(), values.clone()],
            default_blob,
            dynamic_defaults: vec![
                direct_dynamic_default(
                    &label,
                    acacia_binary::Value::Integer(i64::from(marker + 2)),
                ),
                direct_dynamic_default(
                    &values,
                    acacia_binary::Value::Array(vec![
                        acacia_binary::Value::Integer(i64::from(marker + 3)),
                        acacia_binary::Value::Integer(i64::from(marker + 4)),
                    ]),
                ),
            ],
        },
    }
}

pub(super) fn direct_reference_defaults(
    full_name: &str,
    marker: u8,
) -> SerializedReferenceTypeDefaults {
    let entry = direct_reference_type_entry(full_name, marker);
    SerializedReferenceTypeDefaults {
        full_name: entry.full_name,
        type_id: entry.field_blob.type_id,
        fixed: entry.field_blob.default_blob,
        dynamic: entry
            .field_blob
            .dynamic_defaults
            .into_iter()
            .map(|default| (default.name, default.bytes))
            .collect(),
    }
}

pub(super) fn direct_reference_entry(
    full_name: &str,
    marker: u8,
    next: u64,
) -> SerializedReferenceEntry {
    let defaults = direct_reference_defaults(full_name, marker);
    let mut fixed = defaults.fixed;
    fixed[8..16].copy_from_slice(&next.to_le_bytes());
    SerializedReferenceEntry::new(defaults.type_id, fixed, defaults.dynamic).unwrap()
}

pub(super) fn direct_reference_owner_layout(full_name: &str) -> FieldBlobEntry {
    let targets = direct_dynamic_field(
        "targets",
        DynamicFieldKind::Array,
        FIELD_TAG_REFERENCE_RID,
        0,
        0,
        Vec::new(),
    );
    let list_targets = direct_dynamic_field(
        "list_targets",
        DynamicFieldKind::List,
        FIELD_TAG_REFERENCE_RID,
        0,
        0,
        Vec::new(),
    );
    let dictionary_targets = direct_dynamic_field(
        "dictionary_targets",
        DynamicFieldKind::Dictionary,
        0,
        DYNAMIC_TAG_STRING,
        FIELD_TAG_REFERENCE_RID,
        Vec::new(),
    );
    let set_targets = direct_dynamic_field(
        "set_targets",
        DynamicFieldKind::Set,
        FIELD_TAG_REFERENCE_RID,
        0,
        0,
        Vec::new(),
    );
    let aggregate_targets = direct_dynamic_field(
        "aggregate_targets",
        DynamicFieldKind::Array,
        DYNAMIC_TAG_AGGREGATE,
        0,
        0,
        vec![
            AggregateLeaf {
                path: "Holder.Target".to_string(),
                tag: FIELD_TAG_REFERENCE_RID,
                former_names: Vec::new(),
            },
            AggregateLeaf {
                path: "Weight".to_string(),
                tag: 1,
                former_names: Vec::new(),
            },
        ],
    );
    let dynamic_fields = vec![
        targets,
        list_targets,
        dictionary_targets,
        set_targets,
        aggregate_targets,
    ];
    let empty = acacia_binary::Value::Array(Vec::new());
    FieldBlobEntry {
        network_schema_id: 0,
        type_id: xxhash_rust::xxh64::xxh64(full_name.as_bytes(), 0),
        layout_fingerprint: 0,
        blob_size: 32,
        blob_alignment: 8,
        fields: ["target", "shared_a", "shared_b", "holder.target"]
            .into_iter()
            .enumerate()
            .map(|(index, name)| FieldEntry {
                former_names: Vec::new(),
                replication: Default::default(),
                type_tag: FIELD_TAG_REFERENCE_RID,
                ecs_offset: (index * 8) as u16,
                name: name.to_string(),
            })
            .collect(),
        dynamic_defaults: dynamic_fields
            .iter()
            .map(|field| direct_dynamic_default(field, empty.clone()))
            .collect(),
        dynamic_fields,
        default_blob: vec![0; 32],
    }
}

pub(super) fn direct_reference_metadata(owner_names: &[&str]) -> SerializedReferenceEditorMetadata {
    let contract = direct_field_map_contract();
    let reference_types = vec![
        direct_reference_type_entry("Game.EnemyTarget", 10),
        direct_reference_type_entry("Game.FriendlyTarget", 20),
    ];
    let mut reference_bindings = Vec::new();
    for owner_name in owner_names {
        let owner_type_id = xxhash_rust::xxh64::xxh64(owner_name.as_bytes(), 0);
        for field_name in ["target", "shared_a", "shared_b", "holder.target"] {
            reference_bindings.push(ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Script,
                owner_type_id,
                field_name: field_name.to_string(),
                role: ReferenceFieldRole::Fixed,
                contract_id: ReferenceContractId(0),
            });
        }
        for field_name in ["targets", "list_targets", "set_targets"] {
            reference_bindings.push(ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Script,
                owner_type_id,
                field_name: field_name.to_string(),
                role: ReferenceFieldRole::Dynamic {
                    role: DynamicReferenceRole::Element,
                    aggregate_path: None,
                },
                contract_id: ReferenceContractId(0),
            });
        }
        reference_bindings.push(ReferenceBinding {
            owner_kind: SerializedTypeOwnerKind::Script,
            owner_type_id,
            field_name: "dictionary_targets".to_string(),
            role: ReferenceFieldRole::Dynamic {
                role: DynamicReferenceRole::Value,
                aggregate_path: None,
            },
            contract_id: ReferenceContractId(0),
        });
        reference_bindings.push(ReferenceBinding {
            owner_kind: SerializedTypeOwnerKind::Script,
            owner_type_id,
            field_name: "aggregate_targets".to_string(),
            role: ReferenceFieldRole::Dynamic {
                role: DynamicReferenceRole::Element,
                aggregate_path: Some("Holder.Target".to_string()),
            },
            contract_id: ReferenceContractId(0),
        });
    }
    for reference_type in &reference_types {
        reference_bindings.push(ReferenceBinding {
            owner_kind: SerializedTypeOwnerKind::Reference,
            owner_type_id: reference_type.field_blob.type_id,
            field_name: "Next".to_string(),
            role: ReferenceFieldRole::Fixed,
            contract_id: ReferenceContractId(0),
        });
    }
    let resource = FieldMapResource::from_metadata(
        seal_field_map_metadata_layout_fingerprints(FieldMapMetadata {
            script_types: owner_names
                .iter()
                .map(|name| direct_reference_owner_layout(name))
                .collect(),
            reference_types,
            reference_contracts: vec![contract],
            reference_bindings,
        })
        .unwrap(),
    );
    SerializedReferenceEditorMetadata::from_field_map(&resource)
}

pub(super) fn direct_reference_metadata_for_fields(
    owner_name: &str,
    fixed_fields: &[&str],
    dynamic_fields: &[(&str, DynamicReferenceRole, Option<&str>)],
) -> SerializedReferenceEditorMetadata {
    let owner_type_id = xxhash_rust::xxh64::xxh64(owner_name.as_bytes(), 0);
    let mut owner_layout = direct_reference_owner_layout(owner_name);
    owner_layout
        .fields
        .retain(|field| fixed_fields.contains(&field.name.as_str()));
    owner_layout.dynamic_fields.retain(|field| {
        dynamic_fields
            .iter()
            .any(|(name, _, _)| *name == field.name)
    });
    owner_layout.dynamic_defaults.retain(|default| {
        dynamic_fields
            .iter()
            .any(|(name, _, _)| *name == default.name)
    });
    let reference_types = vec![
        direct_reference_type_entry("Game.EnemyTarget", 10),
        direct_reference_type_entry("Game.FriendlyTarget", 20),
    ];
    let mut reference_bindings = fixed_fields
        .iter()
        .map(|field_name| ReferenceBinding {
            owner_kind: SerializedTypeOwnerKind::Script,
            owner_type_id,
            field_name: (*field_name).to_string(),
            role: ReferenceFieldRole::Fixed,
            contract_id: ReferenceContractId(0),
        })
        .collect::<Vec<_>>();
    reference_bindings.extend(
        dynamic_fields
            .iter()
            .map(|(field_name, role, aggregate_path)| ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Script,
                owner_type_id,
                field_name: (*field_name).to_string(),
                role: ReferenceFieldRole::Dynamic {
                    role: *role,
                    aggregate_path: aggregate_path.map(str::to_string),
                },
                contract_id: ReferenceContractId(0),
            }),
    );
    reference_bindings.extend(
        reference_types
            .iter()
            .map(|reference_type| ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Reference,
                owner_type_id: reference_type.field_blob.type_id,
                field_name: "Next".to_string(),
                role: ReferenceFieldRole::Fixed,
                contract_id: ReferenceContractId(0),
            }),
    );
    let resource = FieldMapResource::from_metadata(
        seal_field_map_metadata_layout_fingerprints(FieldMapMetadata {
            script_types: vec![owner_layout],
            reference_types,
            reference_contracts: vec![direct_field_map_contract()],
            reference_bindings,
        })
        .unwrap(),
    );
    SerializedReferenceEditorMetadata::from_field_map(&resource)
}

pub(super) fn nested_reference_collection_state() -> (EditorState, String, u64) {
    let contract = direct_reference_contract();
    let enemy_id = contract.implementers[0].type_id;
    let owner_name = "Game.NestedOwner";
    let owner_type_id = xxhash_rust::xxh64::xxh64(owner_name.as_bytes(), 0);
    let dynamic = direct_dynamic_field(
        "settings.targets",
        DynamicFieldKind::Array,
        FIELD_TAG_REFERENCE_RID,
        0,
        0,
        Vec::new(),
    );
    let reference_types = vec![
        direct_reference_type_entry("Game.EnemyTarget", 10),
        direct_reference_type_entry("Game.FriendlyTarget", 20),
    ];
    let mut bindings = vec![ReferenceBinding {
        owner_kind: SerializedTypeOwnerKind::Script,
        owner_type_id,
        field_name: dynamic.name.clone(),
        role: ReferenceFieldRole::Dynamic {
            role: DynamicReferenceRole::Element,
            aggregate_path: None,
        },
        contract_id: ReferenceContractId(0),
    }];
    bindings.extend(
        reference_types
            .iter()
            .map(|reference_type| ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Reference,
                owner_type_id: reference_type.field_blob.type_id,
                field_name: "Next".to_string(),
                role: ReferenceFieldRole::Fixed,
                contract_id: ReferenceContractId(0),
            }),
    );
    let resource = FieldMapResource::from_metadata(
        seal_field_map_metadata_layout_fingerprints(FieldMapMetadata {
            script_types: vec![FieldBlobEntry {
                network_schema_id: 0,
                type_id: owner_type_id,
                layout_fingerprint: 0,
                blob_size: 0,
                blob_alignment: 1,
                fields: Vec::new(),
                dynamic_fields: vec![dynamic.clone()],
                default_blob: Vec::new(),
                dynamic_defaults: vec![direct_dynamic_default(
                    &dynamic,
                    acacia_binary::Value::Array(Vec::new()),
                )],
            }],
            reference_types,
            reference_contracts: vec![direct_field_map_contract()],
            reference_bindings: bindings,
        })
        .unwrap(),
    );
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("script://GameAssembly/Game.NestedOwner").unwrap(),
        "NestedOwner",
        "Nested Owner",
        ComponentCategory::Scripting,
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "settings",
        "Settings",
        FieldType::Table {
            fields: vec![acacia_api_desc::field_descriptor!(
                "targets",
                "Targets",
                FieldType::Array {
                    element: Box::new(FieldType::Reference { contract }),
                },
            )],
        },
    ));
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(descriptor);
    let node_id = Uuid::new_v4().to_string();
    let mut node = Node::new(&node_id, "Nested Owner");
    node.components.insert(
        "NestedOwner".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
            "settings".to_string(),
            acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
                "targets".to_string(),
                acacia_binary::Value::Array(vec![acacia_binary::Value::Integer(0)]),
            )])),
        )])),
    );
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_component_manifest(manifest);
    state.set_reference_editor_metadata(SerializedReferenceEditorMetadata::from_field_map(
        &resource,
    ));
    state.set_nodes(vec![node]);
    (state, node_id, enemy_id)
}
