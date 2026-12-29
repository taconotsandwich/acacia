#[test]
fn reference_reload_requires_the_exact_active_schema() {
    let metadata = parse_field_map(&build_reference_field_map_bin()).unwrap();
    let active = FieldMapResource::from_metadata(metadata.clone());
    let exact = FieldMapResource::from_metadata(metadata.clone());
    assert!(active.validate_reference_reload_compatibility(&exact).is_ok());

    let full_name = metadata.reference_types[0].full_name.clone();
    let type_id = metadata.reference_types[0].field_blob.type_id;
    let previous = metadata.reference_types[0].field_blob.layout_fingerprint;
    let mut changed_metadata = metadata;
    changed_metadata.reference_types[0].field_blob.fields[0].name = "Force".to_owned();
    changed_metadata.reference_types[0].field_blob.layout_fingerprint = 0;
    let changed_metadata = crate::field_map::reflection::seal_field_map_metadata_layout_fingerprints(changed_metadata)
        .expect("seal changed reference schema");
    let next = changed_metadata.reference_types[0].field_blob.layout_fingerprint;
    let changed = FieldMapResource::from_metadata(changed_metadata);
    let error = active.validate_reference_reload_compatibility(&changed).unwrap_err();
    assert!(error.to_string().contains(&full_name), "{error}");
    assert_eq!(
        error,
        crate::FieldMapLookupError::ReferenceLayoutFingerprintChanged {
            type_id,
            full_name,
            previous,
            next,
        }
    );
}

#[test]
fn parse_empty_field_map() {
    let data = build_field_map_bin(&[]);
    let entries = parse_field_map(&data).unwrap();
    assert!(entries.script_types.is_empty());
}

#[test]
fn field_map_parses_normalized_reference_contracts_types_and_role_bindings() {
    let metadata = parse_field_map(&build_reference_field_map_bin()).unwrap();
    assert_eq!(metadata.script_types.len(), 1);
    assert_eq!(metadata.reference_types.len(), 1);
    assert_eq!(metadata.reference_contracts.len(), 1);
    assert_eq!(metadata.reference_bindings.len(), 4);
    assert_eq!(metadata.reference_contracts[0].declared_type, "Game.IAbility");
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
    assert!(resource.reference_type_by_name("Game.LegacyFireAbility").is_none());
    assert_eq!(
        resource
            .fixed_reference_contract(SerializedTypeOwnerKind::Script, 0x51, "Ability")
            .unwrap()
            .declared_type,
        "Game.IAbility"
    );
}

#[test]
fn field_map_accepts_closed_generic_reference_type_names() {
    let metadata = parse_field_map(&build_named_reference_field_map_bin(
        "Game.IEffect<Game.Fire>",
        "Game.Burn<Game.Fire>",
    ))
    .unwrap();

    assert_eq!(metadata.reference_contracts[0].declared_type, "Game.IEffect<Game.Fire>");
    assert_eq!(metadata.reference_types[0].full_name, "Game.Burn<Game.Fire>");
}

#[test]
fn field_map_rejects_a_malformed_reference_type_name() {
    let error = parse_field_map(&build_named_reference_field_map_bin(
        "Game.IEffect<Game.Fire",
        "Game.Burn",
    ))
    .unwrap_err();

    assert!(
        error
            .to_string()
            .contains("reference contract declaredType has invalid canonical type name"),
        "unexpected error: {error}"
    );
}

#[test]
fn reference_rid_fixed_and_dynamic_wires_are_u64_le_bounded_by_i64_max() {
    assert_eq!(super::element_fixed_size(FIELD_TAG_REFERENCE_RID), Some(8));
    let field = FieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        type_tag: FIELD_TAG_REFERENCE_RID,
        ecs_offset: 0,
        name: "Ability".into(),
    };
    let mut table = acacia_binary::Table::new();
    table.insert(
        "Ability".into(),
        acacia_binary::Value::Integer(MAX_REFERENCE_RID as i64),
    );
    let blob = value_table_to_blob(&table, std::slice::from_ref(&field), 8);
    assert_eq!(blob, MAX_REFERENCE_RID.to_le_bytes());
    assert_eq!(
        blob_to_value_table(&blob, &[field])["Ability"].as_integer(),
        Some(i64::MAX)
    );

    let dynamic = DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::List,
        element_tag: FIELD_TAG_REFERENCE_RID,
        key_tag: 0,
        value_tag: 0,
        name: "Abilities".into(),
        element_layout: vec![],
        key_layout: vec![],
        value_layout: vec![],
    };
    let value = acacia_binary::Value::Array(vec![
        acacia_binary::Value::Integer(0),
        acacia_binary::Value::Integer(i64::MAX),
    ]);
    let bytes = dynamic_value_to_binary(&value, &dynamic).unwrap();
    assert!(validate_dynamic_field_payload(&bytes, &dynamic));
    assert_eq!(dynamic_binary_to_value(&bytes, &dynamic), Some(value.clone()));

    let mut invalid = 1i32.to_le_bytes().to_vec();
    invalid.extend_from_slice(&(MAX_REFERENCE_RID + 1).to_le_bytes());
    assert!(!validate_dynamic_field_payload(&invalid, &dynamic));
    assert!(
        super::validate_standalone(FIELD_TAG_REFERENCE_RID, &(MAX_REFERENCE_RID + 1).to_le_bytes(), false,).is_err()
    );
    assert!(
        super::array_insert_element(
            &0i32.to_le_bytes(),
            FIELD_TAG_REFERENCE_RID,
            0,
            &(MAX_REFERENCE_RID + 1).to_le_bytes(),
        )
        .is_none()
    );
    assert!(
        dynamic_value_to_binary(
            &acacia_binary::Value::Array(vec![acacia_binary::Value::Integer(-1)]),
            &dynamic
        )
        .is_none()
    );

    let set = DynamicFieldEntry {
        replication: Default::default(),
        kind: DynamicFieldKind::Set,
        name: "UniqueAbilities".into(),
        ..dynamic.clone()
    };
    let set_bytes = dynamic_value_to_binary(&value, &set).unwrap();
    assert!(validate_dynamic_field_payload(&set_bytes, &set));
    assert_eq!(dynamic_binary_to_value(&set_bytes, &set), Some(value.clone()));

    let dictionary = DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_I32,
        value_tag: FIELD_TAG_REFERENCE_RID,
        name: "NamedAbilities".into(),
        element_layout: vec![],
        key_layout: vec![],
        value_layout: vec![],
    };
    let rows = acacia_binary::Value::Array(vec![dictionary_row(
        acacia_binary::Value::Integer(7),
        acacia_binary::Value::Integer(i64::MAX),
    )]);
    let dictionary_bytes = dynamic_value_to_binary(&rows, &dictionary).unwrap();
    assert!(validate_dynamic_field_payload(&dictionary_bytes, &dictionary));
    assert_eq!(dynamic_binary_to_value(&dictionary_bytes, &dictionary), Some(rows));
}

#[test]
fn field_map_rejects_unsupported_versions() {
    let mut data = build_field_map_bin(&[]);
    let unsupported = FIELD_MAP_VERSION + 1;
    assert!(parse_field_map(&data).is_ok());
    data[4..6].copy_from_slice(&unsupported.to_le_bytes());
    assert!(parse_field_map(&data).unwrap_err().to_string().contains(&format!(
        "unsupported field_map version: {unsupported}; expected {FIELD_MAP_VERSION}"
    )));
}

#[test]
fn field_map_v1_rejects_rid_roles_without_a_contract() {
    let entry = crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0x20,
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
        dynamic_fields: vec![],
        default_blob: vec![0; 8],
        dynamic_defaults: vec![],
    })
    .expect("seal canonical v1 field-map fixture");
    assert!(
        parse_field_map(&build_field_map_bin(&[entry]))
            .unwrap_err()
            .to_string()
            .contains("requires a reference contract")
    );
}

fn fixed_layout_entry(fields: Vec<FieldEntry>, blob_size: u32, blob_alignment: u32) -> FieldBlobEntry {
    FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xF1ED,
        layout_fingerprint: MALFORMED_LAYOUT_FINGERPRINT,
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
        former_names: Vec::new(),
        replication: Default::default(),
        type_tag,
        ecs_offset,
        name: name.into(),
    }
}

#[test]
fn field_map_v1_rejects_invalid_fixed_layout_offsets_and_bounds() {
    let non_monotonic = fixed_layout_entry(
        vec![
            fixed_field("Enabled", DYNAMIC_TAG_BOOL, 0),
            fixed_field("Count", DYNAMIC_TAG_I32, 4),
            fixed_field("Short", DYNAMIC_TAG_I16, 2),
        ],
        8,
        4,
    );
    assert!(
        parse_field_map(&build_field_map_bin(&[non_monotonic]))
            .unwrap_err()
            .to_string()
            .contains("non-monotonic offset")
    );

    let overlap = fixed_layout_entry(
        vec![
            fixed_field("Count", DYNAMIC_TAG_I32, 0),
            fixed_field("Short", DYNAMIC_TAG_I16, 2),
        ],
        4,
        4,
    );
    assert!(
        parse_field_map(&build_field_map_bin(&[overlap]))
            .unwrap_err()
            .to_string()
            .contains("overlaps the previous field")
    );

    let misaligned = fixed_layout_entry(
        vec![
            fixed_field("Enabled", DYNAMIC_TAG_BOOL, 0),
            fixed_field("Count", DYNAMIC_TAG_I32, 2),
        ],
        8,
        4,
    );
    assert!(
        parse_field_map(&build_field_map_bin(&[misaligned]))
            .unwrap_err()
            .to_string()
            .contains("is not aligned to 4")
    );

    let out_of_bounds = fixed_layout_entry(vec![fixed_field("Identifier", DYNAMIC_TAG_U64, 0)], 4, 8);
    assert!(
        parse_field_map(&build_field_map_bin(&[out_of_bounds]))
            .unwrap_err()
            .to_string()
            .contains("beyond blob size 4")
    );
}

#[test]
fn field_map_v1_rejects_unsupported_fixed_tags_and_invalid_blob_geometry() {
    let unsupported = fixed_layout_entry(vec![fixed_field("Text", DYNAMIC_TAG_STRING, 0)], 4, 1);
    assert!(
        parse_field_map(&build_field_map_bin(&[unsupported]))
            .unwrap_err()
            .to_string()
            .contains("unsupported type tag 13")
    );

    let insufficient_alignment = fixed_layout_entry(vec![fixed_field("Identifier", DYNAMIC_TAG_U64, 0)], 8, 4);
    assert!(
        parse_field_map(&build_field_map_bin(&[insufficient_alignment]))
            .unwrap_err()
            .to_string()
            .contains("less than required fixed layout alignment 8")
    );

    let partially_aligned_tail = fixed_layout_entry(vec![fixed_field("Count", DYNAMIC_TAG_I32, 0)], 6, 4);
    assert!(
        parse_field_map(&build_field_map_bin(&[partially_aligned_tail]))
            .unwrap_err()
            .to_string()
            .contains("blob size 6 is not a multiple of blob alignment 4")
    );
}

#[test]
fn field_map_rejects_unsorted_and_unused_reference_contracts() {
    let mut unsorted = Vec::new();
    unsorted.extend_from_slice(MAGIC);
    unsorted.extend_from_slice(&FIELD_MAP_VERSION.to_le_bytes());
    unsorted.extend_from_slice(&2u16.to_le_bytes());
    write_test_string(&mut unsorted, "Game.ZContract");
    unsorted.extend_from_slice(&0u16.to_le_bytes());
    write_test_string(&mut unsorted, "Game.AContract");
    unsorted.extend_from_slice(&0u16.to_le_bytes());
    unsorted.extend_from_slice(&0u16.to_le_bytes());
    unsorted.extend_from_slice(&0u16.to_le_bytes());
    assert!(
        parse_field_map(&unsorted)
            .unwrap_err()
            .to_string()
            .contains("strict ordinal declaredType order")
    );

    let implementer_name = "Game.FireAbility";
    let implementer_id = xxhash_rust::xxh64::xxh64(implementer_name.as_bytes(), 0);
    let mut unused = Vec::new();
    unused.extend_from_slice(MAGIC);
    unused.extend_from_slice(&FIELD_MAP_VERSION.to_le_bytes());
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

fn strict_field_map_entry() -> FieldBlobEntry {
    crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 10,
        layout_fingerprint: 0,
        blob_size: 4,
        blob_alignment: 4,
        fields: vec![FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: DYNAMIC_TAG_I32,
            ecs_offset: 0,
            name: "Stats.Count".into(),
        }],
        dynamic_fields: vec![DynamicFieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            kind: DynamicFieldKind::List,
            element_tag: DYNAMIC_TAG_AGGREGATE,
            key_tag: 0,
            value_tag: 0,
            name: "Items".into(),
            element_layout: vec![AggregateLeaf {
                path: "Current.Value".into(),
                tag: DYNAMIC_TAG_I32,
                former_names: Vec::new(),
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
    .expect("seal canonical v1 field-map fixture")
}

#[test]
fn field_map_v1_round_trips_canonical_metadata() {
    let entry = strict_field_map_entry();
    let parsed = parse_field_map(&build_field_map_bin(std::slice::from_ref(&entry))).unwrap();
    assert_eq!(parsed.script_types, vec![entry]);
    let resource = super::FieldMapResource::from_metadata(parsed);
    assert_eq!(resource.get_by_id(10).unwrap().type_id, 10);
    assert!(resource.get_by_id(2).is_none());
}

#[test]
fn field_map_rejects_invalid_canonical_paths() {
    for reserved in ["__acacia", "__acacia.enabled"] {
        let mut reserved_field = strict_field_map_entry();
        reserved_field.fields[0].name = reserved.into();
        let error = parse_field_map(&build_field_map_bin(&[reserved_field])).unwrap_err();
        assert!(error.to_string().contains("reserved script metadata namespace"));
        assert!(error.to_string().contains(reserved));
    }

    let mut prefix_collision = strict_field_map_entry();
    prefix_collision.dynamic_fields[0].name = "Stats.Count.More".into();
    prefix_collision.dynamic_defaults[0].name = "Stats.Count.More".into();
    assert!(parse_field_map(&build_field_map_bin(&[prefix_collision])).is_err());

    let first = strict_field_map_entry();
    let mut second = strict_field_map_entry();
    second.type_id = first.type_id;
    assert!(parse_field_map(&build_field_map_bin(&[first, second])).is_err());

    let mut invalid_utf8 = build_field_map_bin(&[strict_field_map_entry()]);
    let offset = invalid_utf8
        .windows("Stats.Count".len())
        .position(|window| window == b"Stats.Count")
        .unwrap();
    invalid_utf8[offset] = 0xff;
    assert_eq!(
        parse_field_map(&invalid_utf8).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
}

#[test]
fn field_map_v1_defaults_accept_only_canonical_paths() {
    let data = replace_single_entry_defaults(
        build_field_map_bin(&[strict_field_map_entry()]),
        r#"{"Legacy.Count":0,"Items":[]}"#,
    );
    assert!(
        parse_field_map(&data)
            .unwrap_err()
            .to_string()
            .contains("non-canonical field")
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

    assert!(
        parse_field_map(&build_with_first_defaults(
            br#"{"Ability":null,"Abilities":[1],"Lookup":null,"Nested":null}"#,
        ))
        .unwrap_err()
        .to_string()
        .contains("reference collection Abilities must be null")
    );

    assert!(
        parse_field_map(&build_with_first_defaults(
            br#"{"Ability":null,"Abilities":null,"Lookup":null,"Nested":[{"Ability":1}]}"#,
        ))
        .unwrap_err()
        .to_string()
        .contains("reference leaf Nested.Ability must be null or RID zero")
    );
}
