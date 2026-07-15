#[test]
fn layout_fingerprint_tracks_shape_and_declared_contract_not_aliases() {
    let original = fixture_metadata();
    let original_schema = FieldMapResource::from_metadata(original.clone()).reference_schema();
    let original_id = original_schema.reference_layout_id(TYPE_A).unwrap();
    assert_ne!(original_id.get(), 0);
    assert_ne!(original_id.get(), TYPE_A);

    let mut alias_only = original.clone();
    alias_only.reference_types[0]
        .field_blob
        .type_aliases
        .push(0xdead);
    alias_only.reference_types[0].field_blob.fields[0]
        .aliases
        .push("OldNext".to_owned());
    alias_only.reference_contracts[0].implementers.reverse();
    let alias_schema = FieldMapResource::from_metadata(alias_only).reference_schema();
    assert_eq!(alias_schema.reference_layout_id(TYPE_A), Some(original_id));
    assert_eq!(
        alias_schema.reference_type_name(0xdead),
        Some("Game.ReferenceA")
    );

    let mut contract_changed = original.clone();
    contract_changed.reference_contracts[0].declared_type = "Game.IOther".to_owned();
    let contract_schema = FieldMapResource::from_metadata(contract_changed).reference_schema();
    assert_ne!(
        contract_schema.reference_layout_id(TYPE_A),
        Some(original_id)
    );

    let mut shape_changed = original;
    shape_changed.reference_types[0].field_blob.fields[0].name = "OtherNext".to_owned();
    let binding = shape_changed
        .reference_bindings
        .iter_mut()
        .find(|binding| {
            binding.owner_kind == SerializedTypeOwnerKind::Reference
                && binding.field_name == "Next"
        })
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
        crate::field_map::seal_field_map_metadata_layout_fingerprints(layout_changed).unwrap();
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

    let mut alias_collision = fixture_metadata();
    alias_collision.reference_types[0]
        .field_blob
        .type_aliases
        .push(0xdead);
    alias_collision.reference_types[1]
        .field_blob
        .type_aliases
        .push(0xdead);
    assert!(matches!(
        FieldMapResource::from_metadata(alias_collision)
            .reference_schema()
            .canonical_network_digest(),
        Err(ReferenceTableError::InvalidSchema(message))
            if message.contains("alias")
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

    let mut script_alias_collision = fixture_metadata();
    let mut second_script = script_alias_collision.script_types[0].clone();
    second_script.type_id = SCRIPT + 1;
    second_script.type_aliases.clear();
    script_alias_collision.script_types[0]
        .type_aliases
        .push(second_script.type_id);
    script_alias_collision.script_types.push(second_script);
    assert!(matches!(
        FieldMapResource::from_metadata(script_alias_collision)
            .reference_schema()
            .canonical_network_digest(),
        Err(ReferenceTableError::InvalidSchema(message))
            if message.contains("also registered as an alias")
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
    metadata.script_types[0]
        .dynamic_fields
        .push(DynamicFieldEntry {
            replication: Default::default(),
            kind: DynamicFieldKind::Dictionary,
            element_tag: 0,
            key_tag: FIELD_TAG_REFERENCE_RID,
            value_tag: DYNAMIC_TAG_I32,
            name: "BadKeys".to_owned(),
            aliases: Vec::new(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
        });
    metadata.script_types[0]
        .dynamic_defaults
        .push(DynamicFieldDefault {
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
    assert!(
        record_layout_signature(&mut signatures, ReferenceLayoutId(0), vec![1], "Zero")
            .is_err()
    );
    record_layout_signature(&mut signatures, ReferenceLayoutId(7), vec![1], "First").unwrap();
    record_layout_signature(&mut signatures, ReferenceLayoutId(7), vec![1], "Same").unwrap();
    assert!(record_layout_signature(
        &mut signatures,
        ReferenceLayoutId(7),
        vec![2],
        "Collision"
    )
    .is_err());
}

#[test]
fn maximum_rid_allocates_once_then_exhausts_without_reuse() {
    let mut table = new_table();
    table.next_id = MAX_REFERENCE_ID;
    let id = table.create(TYPE_B).unwrap();
    assert_eq!(id.get(), MAX_REFERENCE_ID);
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
