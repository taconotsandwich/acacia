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
    crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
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
    crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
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

fn fieldless_script_entry(name: &str) -> FieldBlobEntry {
    crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: xxhash_rust::xxh64::xxh64(name.as_bytes(), 0),
        layout_fingerprint: 0,
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: Vec::new(),
        default_blob: Vec::new(),
        dynamic_defaults: Vec::new(),
    })
    .expect("seal fieldless script fixture")
}

/// Parse a field map of two fieldless scripts whose manifest rows carry the
/// given `formerNames` JSON (or none).
fn parse_scripts_with_former_names(
    walker: Option<&str>,
    runner: Option<&str>,
) -> std::io::Result<crate::field_map::FieldMapResource> {
    let row = |name: &str, former: Option<&str>| {
        let former = former
            .map(|former| format!(r#","formerNames":{former}"#))
            .unwrap_or_default();
        format!(
            r#"{{"fullName":"{name}","name":"x","typeId":{},"callbackMask":0,"dimension":"general"{former}}}"#,
            xxhash_rust::xxh64::xxh64(name.as_bytes(), 0)
        )
    };
    let manifest = format!(
        r#"{{"schemaVersion":{BEHAVIOR_MANIFEST_SCHEMA},"behaviors":[{},{}]}}"#,
        row("Game.Walker", walker),
        row("Game.Runner", runner)
    );
    parse_named_field_map(
        &build_field_map_bin(&[
            fieldless_script_entry("Game.Walker"),
            fieldless_script_entry("Game.Runner"),
        ]),
        manifest.as_bytes(),
    )
}

#[test]
fn behavior_manifest_former_names_name_the_renamed_script() {
    let map = parse_scripts_with_former_names(Some(r#"["Game.Mover","Old.Mover"]"#), None)
        .expect("distinct former script names must load");
    assert_eq!(map.current_script_name("Game.Mover"), Some("Game.Walker"));
    assert_eq!(map.current_script_name("Old.Mover"), Some("Game.Walker"));
    assert_eq!(map.current_script_name("Game.Walker"), None);
    assert_eq!(map.current_script_name("Game.Runner"), None);
    assert!(
        map.get_by_name("Game.Mover").is_none(),
        "a former name is not a canonical script name"
    );

    for (walker, runner, expected) in [
        (r#"["Game.Runner"]"#, None, "another script already has or claims"),
        (r#"["Game.Mover"]"#, Some(r#"["Game.Mover"]"#), "another script already has or claims"),
        (r#"["Game.Mover","Game.Mover"]"#, None, "another script already has or claims"),
        ("[]", None, "nonempty array of nonempty names"),
        (r#"[""]"#, None, "nonempty array of nonempty names"),
        (r#""Game.Mover""#, None, "nonempty array of nonempty names"),
    ] {
        let error = match parse_scripts_with_former_names(Some(walker), runner) {
            Ok(_) => panic!("{walker} / {runner:?} must be rejected"),
            Err(error) => error,
        };
        assert!(
            error.to_string().contains(expected),
            "{walker} / {runner:?}: unexpected error {error}"
        );
    }
}
