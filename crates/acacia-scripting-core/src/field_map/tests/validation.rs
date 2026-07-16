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
