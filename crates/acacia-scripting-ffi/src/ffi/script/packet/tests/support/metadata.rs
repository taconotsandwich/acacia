use super::*;

pub(crate) fn field_map_metadata(
    script_types: &[u64],
    include_dynamic_rid_list: bool,
) -> FieldMapMetadata {
    let scripts = script_types
        .iter()
        .map(|type_id| {
            let mut dynamic_fields = default_dynamic_fields();
            let mut dynamic_defaults = default_dynamic_values();
            if include_dynamic_rid_list {
                dynamic_fields.push(DynamicFieldEntry {
                    replication: Default::default(),
                    kind: DynamicFieldKind::List,
                    element_tag: FIELD_TAG_REFERENCE_RID,
                    key_tag: 0,
                    value_tag: 0,
                    name: "DynamicTargets".to_owned(),
                    aliases: Vec::new(),
                    element_layout: Vec::new(),
                    key_layout: Vec::new(),
                    value_layout: Vec::new(),
                });
                dynamic_defaults.push(DynamicFieldDefault {
                    name: "DynamicTargets".to_owned(),
                    bytes: 0i32.to_le_bytes().to_vec(),
                });
            }
            acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
                network_schema_id: 0,
                type_id: *type_id,
                layout_fingerprint: 0,
                type_aliases: Vec::new(),
                blob_size: 8,
                blob_alignment: 8,
                fields: vec![FieldEntry {
                    replication: Default::default(),
                    type_tag: FIELD_TAG_REFERENCE_RID,
                    ecs_offset: 0,
                    name: "Target".to_owned(),
                    aliases: Vec::new(),
                }],
                dynamic_fields,
                default_blob: vec![0; 8],
                dynamic_defaults,
            })
            .expect("seal canonical v8 field-map fixture")
        })
        .collect::<Vec<_>>();
    let mut bindings = script_types
        .iter()
        .map(|type_id| ReferenceBinding {
            owner_kind: SerializedTypeOwnerKind::Script,
            owner_type_id: *type_id,
            field_name: "Target".to_owned(),
            role: ReferenceFieldRole::Fixed,
            contract_id: ReferenceContractId(0),
        })
        .collect::<Vec<_>>();
    bindings.push(ReferenceBinding {
        owner_kind: SerializedTypeOwnerKind::Reference,
        owner_type_id: REFERENCE_TYPE,
        field_name: "Child".to_owned(),
        role: ReferenceFieldRole::Fixed,
        contract_id: ReferenceContractId(0),
    });
    for type_id in script_types {
        bindings.push(ReferenceBinding {
            owner_kind: SerializedTypeOwnerKind::Script,
            owner_type_id: *type_id,
            field_name: "DynamicTarget".to_owned(),
            role: ReferenceFieldRole::Dynamic {
                role: DynamicReferenceRole::Value,
                aggregate_path: None,
            },
            contract_id: ReferenceContractId(0),
        });
        if include_dynamic_rid_list {
            bindings.push(ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Script,
                owner_type_id: *type_id,
                field_name: "DynamicTargets".to_owned(),
                role: ReferenceFieldRole::Dynamic {
                    role: DynamicReferenceRole::Element,
                    aggregate_path: None,
                },
                contract_id: ReferenceContractId(0),
            });
        }
    }
    acacia_scripting_core::field_map::seal_field_map_metadata_layout_fingerprints(
        FieldMapMetadata {
            script_types: scripts,
            reference_types: vec![ReferenceTypeEntry {
                full_name: "Packet.Reference".to_owned(),
                factory_eligible: true,
                field_blob: FieldBlobEntry {
                    network_schema_id: 0,
                    type_id: REFERENCE_TYPE,
                    layout_fingerprint: 0,
                    type_aliases: Vec::new(),
                    blob_size: 16,
                    blob_alignment: 8,
                    fields: vec![
                        FieldEntry {
                            replication: Default::default(),
                            type_tag: DYNAMIC_TAG_I32,
                            ecs_offset: 0,
                            name: "Value".to_owned(),
                            aliases: Vec::new(),
                        },
                        FieldEntry {
                            replication: Default::default(),
                            type_tag: FIELD_TAG_REFERENCE_RID,
                            ecs_offset: 8,
                            name: "Child".to_owned(),
                            aliases: Vec::new(),
                        },
                    ],
                    dynamic_fields: Vec::new(),
                    default_blob: vec![0; 16],
                    dynamic_defaults: Vec::new(),
                },
            }],
            reference_contracts: vec![ReferenceContract {
                declared_type: "Packet.IReference".to_owned(),
                implementers: vec![ReferenceImplementer {
                    full_name: "Packet.Reference".to_owned(),
                    type_id: REFERENCE_TYPE,
                }],
            }],
            reference_bindings: bindings,
        },
    )
    .expect("seal packet reference metadata")
}

fn default_dynamic_fields() -> Vec<DynamicFieldEntry> {
    vec![
        DynamicFieldEntry {
            replication: Default::default(),
            kind: DynamicFieldKind::Scalar,
            element_tag: 0,
            key_tag: 0,
            value_tag: FIELD_TAG_REFERENCE_RID,
            name: "DynamicTarget".to_owned(),
            aliases: Vec::new(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
        },
        DynamicFieldEntry {
            replication: Default::default(),
            kind: DynamicFieldKind::Scalar,
            element_tag: 0,
            key_tag: 0,
            value_tag: DYNAMIC_TAG_STRING,
            name: "Label".to_owned(),
            aliases: Vec::new(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
        },
        DynamicFieldEntry {
            replication: Default::default(),
            kind: DynamicFieldKind::List,
            element_tag: DYNAMIC_TAG_I32,
            key_tag: 0,
            value_tag: 0,
            name: "Values".to_owned(),
            aliases: Vec::new(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
        },
    ]
}

fn default_dynamic_values() -> Vec<DynamicFieldDefault> {
    vec![
        DynamicFieldDefault {
            name: "DynamicTarget".to_owned(),
            bytes: vec![0; 8],
        },
        DynamicFieldDefault {
            name: "Label".to_owned(),
            bytes: (-1i32).to_le_bytes().to_vec(),
        },
        DynamicFieldDefault {
            name: "Values".to_owned(),
            bytes: 0i32.to_le_bytes().to_vec(),
        },
    ]
}
