#[test]
fn layout_fingerprint_tracks_shape_and_declared_contract() {
    let original = fixture_metadata();
    let original_schema = FieldMapResource::from_metadata(original.clone()).reference_schema();
    let original_id = original_schema.reference_layout_id(TYPE_A).unwrap();
    assert_ne!(original_id.value(), 0);
    assert_ne!(original_id.value(), TYPE_A);

    let mut reordered = original.clone();
    reordered.reference_contracts[0].implementers.reverse();
    let reordered_schema = FieldMapResource::from_metadata(reordered).reference_schema();
    assert_eq!(reordered_schema.reference_layout_id(TYPE_A), Some(original_id));
    assert!(reordered_schema.reference_type_name(0xdead).is_none());

    let mut contract_changed = original.clone();
    contract_changed.reference_contracts[0].declared_type = "Game.IOther".to_owned();
    let contract_schema = FieldMapResource::from_metadata(contract_changed).reference_schema();
    assert_ne!(contract_schema.reference_layout_id(TYPE_A), Some(original_id));

    let mut shape_changed = original;
    shape_changed.reference_types[0].field_blob.fields[0].name = "OtherNext".to_owned();
    let binding = shape_changed
        .reference_bindings
        .iter_mut()
        .find(|binding| binding.owner_kind == SerializedTypeOwnerKind::Reference && binding.field_name == "Next")
        .unwrap();
    binding.field_name = "OtherNext".to_owned();
    let shape_schema = FieldMapResource::from_metadata(shape_changed).reference_schema();
    assert_ne!(shape_schema.reference_layout_id(TYPE_A), Some(original_id));
}

#[test]
fn canonical_network_digest_is_order_independent_and_covers_reference_factories() {
    let original = fixture_metadata();
    let original_digest = FieldMapResource::from_metadata(original.clone())
        .reference_schema()
        .canonical_network_digest()
        .unwrap();

    let mut reordered = original.clone();
    reordered.script_types.reverse();
    reordered.reference_types.reverse();
    reordered.reference_bindings.reverse();
    let last_contract = u16::try_from(reordered.reference_contracts.len() - 1).unwrap();
    for binding in &mut reordered.reference_bindings {
        binding.contract_id.0 = last_contract - binding.contract_id.0;
    }
    reordered.reference_contracts.reverse();
    for contract in &mut reordered.reference_contracts {
        contract.implementers.reverse();
    }
    assert_eq!(
        FieldMapResource::from_metadata(reordered)
            .reference_schema()
            .canonical_network_digest()
            .unwrap(),
        original_digest
    );

    let mut membership_changed = original.clone();
    membership_changed.reference_contracts[0].implementers.pop();
    assert_ne!(
        FieldMapResource::from_metadata(membership_changed)
            .reference_schema()
            .canonical_network_digest()
            .unwrap(),
        original_digest
    );

    let mut factory_changed = original.clone();
    factory_changed.reference_types[1].factory_eligible = false;
    assert_ne!(
        FieldMapResource::from_metadata(factory_changed)
            .reference_schema()
            .canonical_network_digest()
            .unwrap(),
        original_digest
    );

    let mut layout_changed = original;
    layout_changed.reference_types[1].field_blob.fields[0].name = "OtherValue".to_owned();
    let layout_changed =
        crate::field_map::reflection::seal_field_map_metadata_layout_fingerprints(layout_changed).unwrap();
    assert_ne!(
        FieldMapResource::from_metadata(layout_changed)
            .reference_schema()
            .canonical_network_digest()
            .unwrap(),
        original_digest
    );
}

#[test]
fn invalid_reference_graphs_cannot_produce_a_network_digest() {
    let mut absent_implementer = fixture_metadata();
    absent_implementer
        .reference_types
        .retain(|entry| entry.field_blob.type_id != TYPE_B);
    assert!(matches!(
        FieldMapResource::from_metadata(absent_implementer)
            .reference_schema()
            .canonical_network_digest(),
        Err(ReferenceTableError::InvalidSchema(message))
            if message.contains("absent concrete type")
    ));

    let mut orphan_binding = fixture_metadata();
    orphan_binding.reference_bindings[0].owner_type_id = 0xffff;
    assert!(matches!(
        FieldMapResource::from_metadata(orphan_binding)
            .reference_schema()
            .canonical_network_digest(),
        Err(ReferenceTableError::InvalidSchema(message))
            if message.contains("absent canonical")
    ));

    let mut duplicate_binding = fixture_metadata();
    duplicate_binding
        .reference_bindings
        .push(duplicate_binding.reference_bindings[0].clone());
    assert!(matches!(
        FieldMapResource::from_metadata(duplicate_binding)
            .reference_schema()
            .canonical_network_digest(),
        Err(ReferenceTableError::InvalidSchema(message))
            if message.contains("repeats a binding")
    ));

    let mut missing_binding = fixture_metadata();
    missing_binding.reference_bindings.retain(|binding| {
        binding.owner_kind != SerializedTypeOwnerKind::Script
            || binding.owner_type_id != SCRIPT
            || binding.field_name != "Root"
    });
    assert!(matches!(
        FieldMapResource::from_metadata(missing_binding)
            .reference_schema()
            .canonical_network_digest(),
        Err(ReferenceTableError::InvalidSchema(message))
            if message.contains("exactly match every RID-bearing field role")
    ));

    let mut duplicate_type = fixture_metadata();
    duplicate_type
        .reference_types
        .push(duplicate_type.reference_types[0].clone());
    assert!(matches!(
        FieldMapResource::from_metadata(duplicate_type)
            .reference_schema()
            .canonical_network_digest(),
        Err(ReferenceTableError::InvalidSchema(message))
            if message.contains("repeats canonical type ID")
    ));

    let mut duplicate_script = fixture_metadata();
    duplicate_script
        .script_types
        .push(duplicate_script.script_types[0].clone());
    assert!(matches!(
        FieldMapResource::from_metadata(duplicate_script)
            .reference_schema()
            .canonical_network_digest(),
        Err(ReferenceTableError::InvalidSchema(message))
            if message.contains("script metadata repeats canonical type ID")
    ));
}

#[test]
fn unknown_and_non_factory_concrete_types_are_rejected() {
    let mut metadata = fixture_metadata();
    metadata.reference_types[1].factory_eligible = false;
    let schema = FieldMapResource::from_metadata(metadata).reference_schema();
    let mut table = ScriptReferenceTable::new(schema);
    assert!(matches!(
        table.create(0xffff),
        Err(ReferenceTableError::UnknownConcreteType(0xffff))
    ));
    assert!(matches!(
        table.create(TYPE_B),
        Err(ReferenceTableError::ReferenceTypeNotFactoryEligible { .. })
    ));
}

#[test]
fn dictionary_rid_keys_poison_the_schema() {
    let mut metadata = fixture_metadata();
    let lookup = metadata.reference_types[0]
        .field_blob
        .dynamic_fields
        .iter_mut()
        .find(|field| field.name == "Lookup")
        .unwrap();
    lookup.key_tag = FIELD_TAG_REFERENCE_RID;
    let schema = FieldMapResource::from_metadata(metadata).reference_schema();
    let mut table = ScriptReferenceTable::new(schema);
    assert!(matches!(
        table.create(TYPE_A),
        Err(ReferenceTableError::InvalidSchema(message)) if message.contains("RID dictionary key")
    ));
}

#[test]
fn owner_payload_role_surface_rejects_rid_dictionary_keys() {
    let mut metadata = fixture_metadata();
    metadata.script_types[0].dynamic_fields.push(DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: FIELD_TAG_REFERENCE_RID,
        value_tag: DYNAMIC_TAG_I32,
        name: "BadKeys".to_owned(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    });
    metadata.script_types[0].dynamic_defaults.push(DynamicFieldDefault {
        name: "BadKeys".to_owned(),
        bytes: 0i32.to_le_bytes().to_vec(),
    });
    let schema = FieldMapResource::from_metadata(metadata).reference_schema();
    let payload = ReferencePayload::new(
        vec![0; 8],
        BTreeMap::from([("BadKeys".to_owned(), 0i32.to_le_bytes().to_vec())]),
    );
    let error = schema
        .owner_payload_reference_roles(SerializedTypeOwnerKind::Script, SCRIPT, &payload)
        .unwrap_err();
    assert!(
        matches!(
            &error,
            ReferenceTableError::InvalidSchema(message)
                if message.contains("RID dictionary key")
        ),
        "{error:?}"
    );
}

#[test]
fn layout_signature_registry_rejects_zero_and_distinct_collisions() {
    let mut signatures = HashMap::new();
    assert!(record_layout_signature(&mut signatures, ReferenceLayoutId(0), vec![1], "Zero").is_err());
    record_layout_signature(&mut signatures, ReferenceLayoutId(7), vec![1], "First").unwrap();
    record_layout_signature(&mut signatures, ReferenceLayoutId(7), vec![1], "Same").unwrap();
    assert!(record_layout_signature(&mut signatures, ReferenceLayoutId(7), vec![2], "Collision").is_err());
}

#[test]
fn maximum_rid_allocates_once_then_exhausts_without_reuse() {
    let mut table = new_table();
    table.next_id = MAX_REFERENCE_ID;
    let id = table.create(TYPE_B).unwrap();
    assert_eq!(id.value(), MAX_REFERENCE_ID);
    assert!(matches!(
        table.create(TYPE_B),
        Err(ReferenceTableError::ReferenceIdExhausted)
    ));
    table.remove(id).unwrap();
    assert!(matches!(
        table.create(TYPE_B),
        Err(ReferenceTableError::ReferenceIdExhausted)
    ));
}

#[test]
fn registration_uses_clone_glue_and_is_idempotent() {
    let mut world = World::new();
    let first = ScriptReferenceTable::register(&mut world);
    let second = ScriptReferenceTable::register(&mut world);
    assert_eq!(first, second);
}

#[test]
fn replicated_digest_maps_script_owners_and_excludes_unreachable_private_types() {
    let original = fixture_metadata();
    let baseline = FieldMapResource::from_metadata(original.clone())
        .reference_schema()
        .replicated_network_digest(|owner, field| (owner == SCRIPT && field == "Root").then_some(u64::MAX))
        .unwrap();

    let mut client = original.clone();
    client.script_types[0].type_id = SCRIPT + 1;
    for binding in &mut client.reference_bindings {
        if binding.owner_kind == SerializedTypeOwnerKind::Script {
            binding.owner_type_id = SCRIPT + 1;
        }
    }
    let mut cache = client.reference_types[1].clone();
    cache.full_name = "Client.Cache".into();
    cache.field_blob.type_id = u64::MAX;
    client.reference_types.push(cache);
    let contract_id = ReferenceContractId(client.reference_contracts.len() as u16);
    client.reference_contracts.push(ReferenceContract {
        declared_type: "Client.Cache".into(),
        implementers: vec![ReferenceImplementer {
            full_name: "Client.Cache".into(),
            type_id: u64::MAX,
        }],
    });
    client.script_types[0].fields.push(FieldEntry {
        former_names: Vec::new(),
        name: "Cache".into(),
        type_tag: FIELD_TAG_REFERENCE_RID,
        ecs_offset: 8,
        replication: Default::default(),
    });
    client.script_types[0].blob_size = 16;
    client.script_types[0].default_blob.resize(16, 0);
    client.reference_bindings.push(ReferenceBinding {
        owner_kind: SerializedTypeOwnerKind::Script,
        owner_type_id: SCRIPT + 1,
        field_name: "Cache".into(),
        role: ReferenceFieldRole::Fixed,
        contract_id,
    });
    let client = crate::field_map::reflection::seal_field_map_metadata_layout_fingerprints(client).unwrap();
    let client = FieldMapResource::from_metadata(client).reference_schema();
    assert_eq!(
        baseline,
        client
            .replicated_network_digest(|owner, field| (owner == SCRIPT + 1 && field == "Root").then_some(u64::MAX))
            .unwrap()
    );

    let mut changed = original.clone();
    changed.reference_types[1].field_blob.fields[0].name = "DifferentValue".into();
    let changed = crate::field_map::reflection::seal_field_map_metadata_layout_fingerprints(changed).unwrap();
    assert_ne!(
        baseline,
        FieldMapResource::from_metadata(changed)
            .reference_schema()
            .replicated_network_digest(|owner, field| (owner == SCRIPT && field == "Root").then_some(u64::MAX))
            .unwrap()
    );

    assert_eq!(
        FieldMapResource::from_metadata(original)
            .reference_schema()
            .replicated_network_digest(|_, _| None)
            .unwrap(),
        ReferenceSchema::empty().canonical_network_digest().unwrap()
    );
}

#[test]
fn canonical_payload_moves_a_former_dynamic_key_to_the_renamed_field() {
    let mut metadata = fixture_metadata();
    let original_id = FieldMapResource::from_metadata(metadata.clone())
        .reference_schema()
        .reference_layout_id(TYPE_A);
    metadata.reference_types[0]
        .field_blob
        .dynamic_fields
        .iter_mut()
        .find(|field| field.name == "List")
        .unwrap()
        .former_names = vec!["Items".to_owned(), "Entries".to_owned()];
    let schema = FieldMapResource::from_metadata(metadata).reference_schema();
    assert_eq!(schema.reference_layout_id(TYPE_A), original_id);

    let current = payload_a(Targets::default());
    let mut former = current.clone();
    let list = former.dynamic.remove("List").unwrap();
    former.dynamic.insert("Items".to_owned(), list);
    let (_, canonical) = schema.canonicalize_reference_payload(TYPE_A, &former).unwrap();
    assert_eq!(canonical, current);

    let mut both = current.clone();
    both.dynamic.insert("Entries".to_owned(), collection(&[]));
    both.dynamic.insert("Items".to_owned(), vec![0xff]);
    let (_, canonical) = schema.canonicalize_reference_payload(TYPE_A, &both).unwrap();
    assert_eq!(canonical, current, "the current key wins and former ones are dropped");
}

#[test]
fn empty_canonical_network_digest_pins_length_prefixes_and_header() {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&(23u32).to_le_bytes());
    bytes.extend_from_slice(b"acacia-reference-schema");
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    let mut hasher = xxhash_rust::xxh3::Xxh3::new();
    hasher.update(&bytes);
    let expected = hasher.digest128();
    assert_eq!(
        ReferenceSchema::empty().canonical_network_digest().unwrap().value(),
        expected
    );
}

#[test]
fn fingerprint_helpers_cover_dynamic_layouts_role_contracts_and_rid_dictionary_keys() {
    use super::fingerprints::reference_layout_fingerprint;

    let base_meta = fixture_metadata();
    let empty_resource = FieldMapResource::new();
    let ref_b_plain = ReferenceTypeEntry {
        full_name: "Game.Plain".to_owned(),
        factory_eligible: true,
        field_blob: field_blob(TYPE_B, 4, Vec::new(), Vec::new(), Vec::new()),
    };
    let mut ref_b_dynamic = ref_b_plain.clone();
    ref_b_dynamic.field_blob.dynamic_fields.push(DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::List,
        element_tag: DYNAMIC_TAG_I32,
        key_tag: 0,
        value_tag: 0,
        name: "Numbers".to_owned(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    });
    assert_ne!(
        reference_layout_fingerprint(&empty_resource, &ref_b_plain).unwrap(),
        reference_layout_fingerprint(&empty_resource, &ref_b_dynamic).unwrap(),
    );

    let ref_c_id = xxhash_rust::xxh64::xxh64(b"Game.AggCarrier", 0);
    let make_contract_resource = |declared_type: &str| {
        let ref_c = ReferenceTypeEntry {
            full_name: "Game.AggCarrier".to_owned(),
            factory_eligible: true,
            field_blob: field_blob(
                ref_c_id,
                0,
                Vec::new(),
                vec![DynamicFieldEntry {
                    former_names: Vec::new(),
                    replication: Default::default(),
                    kind: DynamicFieldKind::List,
                    element_tag: DYNAMIC_TAG_AGGREGATE,
                    key_tag: 0,
                    value_tag: 0,
                    name: "Items".to_owned(),
                    element_layout: vec![
                        AggregateLeaf {
                            path: "Count".to_owned(),
                            tag: DYNAMIC_TAG_I32,
                            former_names: Vec::new(),
                        },
                        AggregateLeaf {
                            path: "Ability".to_owned(),
                            tag: FIELD_TAG_REFERENCE_RID,
                            former_names: Vec::new(),
                        },
                    ],
                    key_layout: Vec::new(),
                    value_layout: Vec::new(),
                }],
                vec![DynamicFieldDefault {
                    name: "Items".to_owned(),
                    bytes: 0i32.to_le_bytes().to_vec(),
                }],
            ),
        };
        let meta = FieldMapMetadata {
            script_types: Vec::new(),
            reference_types: vec![ref_c.clone(), base_meta.reference_types[1].clone()],
            reference_contracts: vec![ReferenceContract {
                declared_type: declared_type.to_owned(),
                implementers: vec![ReferenceImplementer {
                    full_name: "Game.ReferenceB".to_owned(),
                    type_id: TYPE_B,
                }],
            }],
            reference_bindings: vec![ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Reference,
                owner_type_id: ref_c_id,
                field_name: "Items".to_owned(),
                role: ReferenceFieldRole::Dynamic {
                    role: DynamicReferenceRole::Element,
                    aggregate_path: Some("Ability".to_owned()),
                },
                contract_id: ReferenceContractId(0),
            }],
        };
        (FieldMapResource::from_metadata(meta), ref_c)
    };
    let (res_one, ref_one) = make_contract_resource("Game.ContractOne");
    let (res_two, ref_two) = make_contract_resource("Game.ContractTwo");
    assert_ne!(
        reference_layout_fingerprint(&res_one, &ref_one).unwrap(),
        reference_layout_fingerprint(&res_two, &ref_two).unwrap(),
    );

    let mut ref_valid_dict = ref_b_plain.clone();
    ref_valid_dict.field_blob.dynamic_fields.push(DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_AGGREGATE,
        value_tag: DYNAMIC_TAG_I32,
        name: "KeyAgg".to_owned(),
        element_layout: Vec::new(),
        key_layout: vec![AggregateLeaf {
            path: "Id".to_owned(),
            tag: DYNAMIC_TAG_I32,
            former_names: Vec::new(),
        }],
        value_layout: Vec::new(),
    });
    assert!(reference_layout_fingerprint(&empty_resource, &ref_valid_dict).is_ok());

    let mut ref_rid_agg_dict = ref_b_plain.clone();
    ref_rid_agg_dict.field_blob.dynamic_fields.push(DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_AGGREGATE,
        value_tag: DYNAMIC_TAG_I32,
        name: "RidAggKey".to_owned(),
        element_layout: Vec::new(),
        key_layout: vec![AggregateLeaf {
            path: "Id".to_owned(),
            tag: FIELD_TAG_REFERENCE_RID,
            former_names: Vec::new(),
        }],
        value_layout: Vec::new(),
    });
    let error = reference_layout_fingerprint(&empty_resource, &ref_rid_agg_dict).unwrap_err();
    assert_eq!(
        error,
        crate::FieldMapLayoutError::ReferenceRidDictionaryKey {
            owner_type_id: ref_rid_agg_dict.field_blob.type_id,
            field: "RidAggKey".to_owned(),
        }
    );

    let direct_rid_dict_script = field_blob(
        SCRIPT,
        0,
        Vec::new(),
        vec![DynamicFieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            kind: DynamicFieldKind::Dictionary,
            element_tag: 0,
            key_tag: FIELD_TAG_REFERENCE_RID,
            value_tag: DYNAMIC_TAG_I32,
            name: "DirectRidKey".to_owned(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
        }],
        Vec::new(),
    );
    let error = script_packet_layout_signature(&direct_rid_dict_script).unwrap_err();
    assert_eq!(
        error,
        crate::FieldMapLayoutError::ScriptRidDictionaryKey {
            field: "DirectRidKey".to_owned(),
        }
    );

    let mut agg_rid_dict_script = direct_rid_dict_script;
    agg_rid_dict_script.dynamic_fields[0].key_tag = DYNAMIC_TAG_AGGREGATE;
    agg_rid_dict_script.dynamic_fields[0].key_layout = vec![AggregateLeaf {
        path: "Target".to_owned(),
        tag: FIELD_TAG_REFERENCE_RID,
        former_names: Vec::new(),
    }];
    let error = script_packet_layout_signature(&agg_rid_dict_script).unwrap_err();
    assert_eq!(
        error,
        crate::FieldMapLayoutError::ScriptRidDictionaryKey {
            field: "DirectRidKey".to_owned(),
        }
    );
}

#[test]
fn schema_api_and_graph_validate_contracts_bindings_and_dictionary_keys() {
    let mut metadata = fixture_metadata();
    metadata.reference_types[0]
        .field_blob
        .dynamic_fields
        .push(DynamicFieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            kind: DynamicFieldKind::List,
            element_tag: DYNAMIC_TAG_I32,
            key_tag: 0,
            value_tag: 0,
            name: "Scores".to_owned(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
        });
    metadata.reference_types[0]
        .field_blob
        .dynamic_defaults
        .push(DynamicFieldDefault {
            name: "Scores".to_owned(),
            bytes: 0i32.to_le_bytes().to_vec(),
        });
    metadata.reference_types[0]
        .field_blob
        .dynamic_fields
        .push(DynamicFieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            kind: DynamicFieldKind::Dictionary,
            element_tag: 0,
            key_tag: DYNAMIC_TAG_AGGREGATE,
            value_tag: DYNAMIC_TAG_I32,
            name: "KeyAgg".to_owned(),
            element_layout: Vec::new(),
            key_layout: vec![AggregateLeaf {
                path: "Key".to_owned(),
                tag: DYNAMIC_TAG_I32,
                former_names: Vec::new(),
            }],
            value_layout: Vec::new(),
        });
    metadata.reference_types[0]
        .field_blob
        .dynamic_defaults
        .push(DynamicFieldDefault {
            name: "KeyAgg".to_owned(),
            bytes: 0i32.to_le_bytes().to_vec(),
        });
    let metadata = crate::field_map::reflection::seal_field_map_metadata_layout_fingerprints(metadata).unwrap();
    let schema = FieldMapResource::from_metadata(metadata).reference_schema();
    assert!(schema.canonical_network_digest().is_ok());

    assert_eq!(
        schema.dynamic_field_contains_reference(SerializedTypeOwnerKind::Reference, TYPE_A, "Scores"),
        Ok(false)
    );
    assert_eq!(
        schema.dynamic_field_contains_reference(SerializedTypeOwnerKind::Reference, TYPE_A, "List"),
        Ok(true)
    );
    assert!(matches!(
        schema.dynamic_field_contains_reference(SerializedTypeOwnerKind::Reference, TYPE_A, "Missing"),
        Err(ReferenceTableError::UnknownMutationField { .. })
    ));

    let script_contracts = schema
        .owner_reference_role_contracts(SerializedTypeOwnerKind::Script, SCRIPT)
        .unwrap();
    assert_eq!(script_contracts.len(), 1);
    assert_eq!(script_contracts[0].field_name, "Root");
    assert_eq!(script_contracts[0].contract.declared_type(), "Game.IReference");

    let mut agg_rid_dict = fixture_metadata();
    agg_rid_dict.script_types[0].dynamic_fields.push(DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_AGGREGATE,
        value_tag: DYNAMIC_TAG_I32,
        name: "BadAggKeys".to_owned(),
        element_layout: Vec::new(),
        key_layout: vec![AggregateLeaf {
            path: "Ref".to_owned(),
            tag: FIELD_TAG_REFERENCE_RID,
            former_names: Vec::new(),
        }],
        value_layout: Vec::new(),
    });
    assert!(matches!(
        FieldMapResource::from_metadata(agg_rid_dict)
            .reference_schema()
            .canonical_network_digest(),
        Err(ReferenceTableError::InvalidSchema(message)) if message.contains("RID dictionary key")
    ));

    let mut direct_rid_dict = fixture_metadata();
    direct_rid_dict.script_types[0].dynamic_fields.push(DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: FIELD_TAG_REFERENCE_RID,
        value_tag: DYNAMIC_TAG_I32,
        name: "BadDirectKeys".to_owned(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    });
    assert!(matches!(
        FieldMapResource::from_metadata(direct_rid_dict)
            .reference_schema()
            .canonical_network_digest(),
        Err(ReferenceTableError::InvalidSchema(message)) if message.contains("RID dictionary key")
    ));

    let mut empty_contract_name = fixture_metadata();
    empty_contract_name.reference_contracts[0].declared_type.clear();
    let empty_contract_name =
        crate::field_map::reflection::seal_field_map_metadata_layout_fingerprints(empty_contract_name).unwrap();
    assert!(matches!(
        FieldMapResource::from_metadata(empty_contract_name)
            .reference_schema()
            .canonical_network_digest(),
        Err(ReferenceTableError::InvalidSchema(message)) if message.contains("repeats or omits its declared type")
    ));

    let mut mismatched_fixed = fixture_metadata();
    mismatched_fixed.script_types[0].fields.insert(
        0,
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: DYNAMIC_TAG_I32,
            ecs_offset: 8,
            name: "Other".to_owned(),
        },
    );
    mismatched_fixed.script_types[0].blob_size = 16;
    mismatched_fixed.script_types[0].default_blob.resize(16, 0);
    mismatched_fixed.reference_bindings[0].field_name = "Other".to_owned();
    assert!(matches!(
        FieldMapResource::from_metadata(mismatched_fixed)
            .reference_schema()
            .canonical_network_digest(),
        Err(ReferenceTableError::InvalidSchema(message)) if message.contains("does not match a RID-bearing field role")
    ));
}

#[test]
fn replicated_network_digest_traverses_only_reachable_reference_bindings() {
    let private_id = xxhash_rust::xxh64::xxh64(b"Game.PrivateCarrier", 0);
    let make_chained = |include_private: bool, type_b_field: &str| {
        let type_a_entry = ReferenceTypeEntry {
            full_name: "Game.ChainA".to_owned(),
            factory_eligible: true,
            field_blob: field_blob(
                TYPE_A,
                8,
                vec![FieldEntry {
                    former_names: Vec::new(),
                    replication: Default::default(),
                    type_tag: FIELD_TAG_REFERENCE_RID,
                    ecs_offset: 0,
                    name: "Next".to_owned(),
                }],
                Vec::new(),
                Vec::new(),
            ),
        };
        let type_b_entry = ReferenceTypeEntry {
            full_name: "Game.ChainB".to_owned(),
            factory_eligible: true,
            field_blob: field_blob(
                TYPE_B,
                4,
                vec![FieldEntry {
                    former_names: Vec::new(),
                    replication: Default::default(),
                    type_tag: DYNAMIC_TAG_I32,
                    ecs_offset: 0,
                    name: type_b_field.to_owned(),
                }],
                Vec::new(),
                Vec::new(),
            ),
        };
        let script = field_blob(
            SCRIPT,
            8,
            vec![FieldEntry {
                former_names: Vec::new(),
                replication: Default::default(),
                type_tag: FIELD_TAG_REFERENCE_RID,
                ecs_offset: 0,
                name: "Root".to_owned(),
            }],
            Vec::new(),
            Vec::new(),
        );
        let mut reference_types = vec![type_a_entry, type_b_entry];
        let mut contracts = vec![
            ReferenceContract {
                declared_type: "Game.IChainA".to_owned(),
                implementers: vec![ReferenceImplementer {
                    full_name: "Game.ChainA".to_owned(),
                    type_id: TYPE_A,
                }],
            },
            ReferenceContract {
                declared_type: "Game.IChainB".to_owned(),
                implementers: vec![ReferenceImplementer {
                    full_name: "Game.ChainB".to_owned(),
                    type_id: TYPE_B,
                }],
            },
        ];
        let mut bindings = vec![
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Script,
                owner_type_id: SCRIPT,
                field_name: "Root".to_owned(),
                role: ReferenceFieldRole::Fixed,
                contract_id: ReferenceContractId(0),
            },
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Reference,
                owner_type_id: TYPE_A,
                field_name: "Next".to_owned(),
                role: ReferenceFieldRole::Fixed,
                contract_id: ReferenceContractId(1),
            },
        ];
        if include_private {
            let private_entry = ReferenceTypeEntry {
                full_name: "Game.PrivateCarrier".to_owned(),
                factory_eligible: true,
                field_blob: field_blob(
                    private_id,
                    8,
                    vec![FieldEntry {
                        former_names: Vec::new(),
                        replication: Default::default(),
                        type_tag: FIELD_TAG_REFERENCE_RID,
                        ecs_offset: 0,
                        name: "PrivateChild".to_owned(),
                    }],
                    Vec::new(),
                    Vec::new(),
                ),
            };
            reference_types.push(private_entry);
            contracts.push(ReferenceContract {
                declared_type: "Game.IPrivate".to_owned(),
                implementers: vec![ReferenceImplementer {
                    full_name: "Game.PrivateCarrier".to_owned(),
                    type_id: private_id,
                }],
            });
            bindings.push(ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Reference,
                owner_type_id: private_id,
                field_name: "PrivateChild".to_owned(),
                role: ReferenceFieldRole::Fixed,
                contract_id: ReferenceContractId(2),
            });
        }
        let sealed = crate::field_map::reflection::seal_field_map_metadata_layout_fingerprints(FieldMapMetadata {
            script_types: vec![script],
            reference_types,
            reference_contracts: contracts,
            reference_bindings: bindings,
        })
        .unwrap();
        FieldMapResource::from_metadata(sealed)
            .reference_schema()
            .replicated_network_digest(|owner, field| (owner == SCRIPT && field == "Root").then_some(u64::MAX))
            .unwrap()
    };

    let with_private = make_chained(true, "Value");
    let without_private = make_chained(false, "Value");
    assert_eq!(with_private, without_private);

    let changed_leaf = make_chained(true, "ChangedValue");
    assert_ne!(with_private, changed_leaf);
}
