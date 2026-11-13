fn former_names_entry(fixed_former: &[&str], dynamic_former: &[&str]) -> FieldBlobEntry {
    let label = DynamicFieldEntry {
        kind: DynamicFieldKind::Scalar,
        replication: Default::default(),
        element_tag: 0,
        key_tag: 0,
        value_tag: DYNAMIC_TAG_STRING,
        name: "Label".into(),
        former_names: dynamic_former.iter().map(|name| (*name).into()).collect(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xF0F0,
        layout_fingerprint: 0,
        blob_size: 8,
        blob_alignment: 4,
        fields: vec![
            FieldEntry {
                replication: ReplicationPolicy::replicated(false, false),
                type_tag: DYNAMIC_TAG_I32,
                ecs_offset: 0,
                name: "Stats.Health".into(),
                former_names: fixed_former.iter().map(|name| (*name).into()).collect(),
            },
            FieldEntry {
                replication: Default::default(),
                type_tag: DYNAMIC_TAG_I32,
                ecs_offset: 4,
                name: "Stats.Armor".into(),
                former_names: vec!["stats.Armor".into()],
            },
        ],
        dynamic_fields: vec![label.clone()],
        default_blob: vec![0; 8],
        dynamic_defaults: vec![DynamicFieldDefault {
            name: "Label".into(),
            bytes: dynamic_value_to_binary(&acacia_binary::Value::String(String::new()), &label)
                .unwrap(),
        }],
    })
    .expect("seal former-name fixture")
}

#[test]
fn field_map_v1_round_trips_former_names_outside_the_layout_identity() {
    let entry = former_names_entry(&["Stats.hp", "stats.Health", "stats.hp"], &["Title"]);
    let parsed = parse_field_map(&build_field_map_bin(std::slice::from_ref(&entry))).unwrap();
    let parsed = &parsed.script_types[0];
    assert_eq!(
        parsed.fields[0].former_names,
        ["Stats.hp", "stats.Health", "stats.hp"]
    );
    assert_eq!(parsed.fields[1].former_names, ["stats.Armor"]);
    assert_eq!(parsed.dynamic_fields[0].former_names, ["Title"]);

    let unnamed = former_names_entry(&[], &[]);
    assert_eq!(entry.layout_fingerprint, unnamed.layout_fingerprint);
    assert_eq!(entry.network_schema_id, unnamed.network_schema_id);
}

#[test]
fn field_map_v1_rejects_former_names_that_collide_with_stored_paths() {
    for (fixed, dynamic, expected) in [
        (&["Label"][..], &[][..], "claimed more than once"),
        (&["stats.Armor"][..], &[][..], "claimed more than once"),
        (&[][..], &["Stats"][..], "prefix collision"),
        (&["Stats.hp"][..], &["Stats.hp.Old"][..], "prefix collision"),
        (&["Stats..hp"][..], &[][..], "invalid canonical path"),
    ] {
        let entry = former_names_entry(fixed, dynamic);
        let error = parse_field_map(&build_field_map_bin(&[entry])).unwrap_err();
        assert!(
            error.to_string().contains(expected),
            "{fixed:?} {dynamic:?}: unexpected error {error}"
        );
    }
}

fn aggregate_former_entry(leaf_former: &[&str]) -> FieldBlobEntry {
    let leaf = |path: &str, former_names: Vec<String>| AggregateLeaf {
        path: path.into(),
        tag: DYNAMIC_TAG_I32,
        former_names,
    };
    crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xF0F1,
        layout_fingerprint: 0,
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![DynamicFieldEntry {
            kind: DynamicFieldKind::List,
            replication: Default::default(),
            element_tag: DYNAMIC_TAG_AGGREGATE,
            key_tag: 0,
            value_tag: 0,
            name: "Points".into(),
            former_names: Vec::new(),
            element_layout: vec![
                leaf(
                    "Point.X",
                    leaf_former.iter().map(|name| (*name).into()).collect(),
                ),
                leaf("Point.Y", Vec::new()),
            ],
            key_layout: Vec::new(),
            value_layout: Vec::new(),
        }],
        default_blob: Vec::new(),
        dynamic_defaults: vec![DynamicFieldDefault {
            name: "Points".into(),
            bytes: 0i32.to_le_bytes().to_vec(),
        }],
    })
    .expect("seal aggregate former-name fixture")
}

#[test]
fn field_map_v1_round_trips_aggregate_leaf_former_names_outside_the_layout_identity() {
    let entry = aggregate_former_entry(&["Point.x", "Spot.X"]);
    let parsed = parse_field_map(&build_field_map_bin(std::slice::from_ref(&entry))).unwrap();
    let layout = &parsed.script_types[0].dynamic_fields[0].element_layout;
    assert_eq!(layout[0].former_names, ["Point.x", "Spot.X"]);
    assert!(layout[1].former_names.is_empty());

    let unnamed = aggregate_former_entry(&[]);
    assert_eq!(entry.layout_fingerprint, unnamed.layout_fingerprint);
    assert_eq!(entry.network_schema_id, unnamed.network_schema_id);

    for (former, expected) in [
        (&["Point.Y"][..], "claimed more than once"),
        (&["Point"][..], "prefix collision"),
        (&["Point..x"][..], "invalid canonical path"),
    ] {
        let error = parse_field_map(&build_field_map_bin(&[aggregate_former_entry(former)]))
            .unwrap_err();
        assert!(
            error.to_string().contains(expected),
            "{former:?}: unexpected error {error}"
        );
    }
}
