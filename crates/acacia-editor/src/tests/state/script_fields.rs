use super::*;

#[test]
fn attach_script_seeds_descriptor_defaults_and_omits_defaultless_fields() {
    let (mut state, node_id) = world_with_field_script(
        "Game.Mover",
        vec![
            field_with_default("speed", FieldType::F32, 3.5_f64),
            field_with_default("loops", FieldType::I32, 2_i64),
            // No default: the key must be omitted from the seeded table.
            acacia_api_desc::field_descriptor!("target", "target", FieldType::String),
        ],
    );

    state.attach_script_to_node(&node_id, "Game.Mover").unwrap();

    let table = attached_script_table(&state, &node_id, "Game.Mover");
    assert_eq!(table.get("speed"), Some(&acacia_binary::Value::Float(3.5)));
    assert_eq!(table.get("loops"), Some(&acacia_binary::Value::Integer(2)));
    assert!(!table.contains_key("target"), "default-less key is omitted");
}

#[test]
fn attach_script_undo_reverts_seeded_table() {
    let (mut state, node_id) =
        world_with_field_script("Game.Mover", vec![field_with_default("speed", FieldType::F32, 3.5_f64)]);

    state.attach_script_to_node(&node_id, "Game.Mover").unwrap();
    assert!(state.nodes[0].scripts.contains_key("Game.Mover"));

    state.undo();
    assert!(
        !state.nodes[0].scripts.contains_key("Game.Mover"),
        "undo removes the attach including its seeded values"
    );
}

#[test]
fn script_inspector_fields_are_descriptor_driven_with_default_fallback() {
    let (mut state, node_id) = world_with_field_script(
        "Game.Mover",
        vec![
            field_with_default("speed", FieldType::F32, 3.5_f64),
            // No default: renders as the field-type default, editable.
            acacia_api_desc::field_descriptor!("target", "target", FieldType::String),
        ],
    );
    state.attach_script_to_node(&node_id, "Game.Mover").unwrap();

    let node = state.expanded_nodes.iter().find(|n| n.id == node_id).unwrap();
    let rows = state.script_inspector_fields(node);

    let speed = rows.iter().find(|f| f.name == "speed").expect("speed row");
    assert_eq!(speed.value, "3.500");
    assert!(speed.editable);
    assert_eq!(speed.editor_kind, "text");

    // The default-less field still renders an editable row (the descriptor
    // drives it even though the key is absent from the seeded table).
    let target = rows.iter().find(|f| f.name == "target").expect("target row");
    assert_eq!(target.value, "");
    assert!(target.editable);
}

#[test]
fn script_component_reference_row_keeps_component_type_filter() {
    let component_type =
        acacia_api_desc::DescriptorRef::new(DescriptorKey::new("script://GameAssembly/Game.Target").unwrap());
    let (mut state, node_id) = world_with_field_script(
        "Game.Mover",
        vec![acacia_api_desc::field_descriptor!(
            "target",
            "Target",
            FieldType::ComponentRef { component_type },
        )],
    );
    state.attach_script_to_node(&node_id, "Game.Mover").unwrap();

    let node = state.expanded_nodes.iter().find(|node| node.id == node_id).unwrap();
    let rows = state.script_inspector_fields(node);
    let target = rows
        .iter()
        .find(|field| field.name == "Target")
        .expect("target component reference row");

    assert_eq!(target.editor_kind, "node");
    assert!(target.editable);
    assert_eq!(target.asset_type.as_deref(), Some("script://GameAssembly/Game.Target"));
}

#[test]
fn set_script_field_writes_defaultless_field_and_is_undoable() {
    let (mut state, node_id) = world_with_field_script(
        "Game.Mover",
        vec![acacia_api_desc::field_descriptor!(
            "target",
            "target",
            FieldType::String
        )],
    );
    state.attach_script_to_node(&node_id, "Game.Mover").unwrap();
    // Pre-condition: the default-less field is absent from the seeded table,
    // so the write path must add it from the descriptor type rather than
    // erroring with UnknownScriptField.
    assert!(!attached_script_table(&state, &node_id, "Game.Mover").contains_key("target"));

    state
        .set_node_script_field(&node_id, "Game.Mover", "target", "Enemy")
        .unwrap();
    assert_eq!(
        attached_script_table(&state, &node_id, "Game.Mover").get("target"),
        Some(&acacia_binary::Value::String("Enemy".to_string()))
    );

    state.undo();
    assert!(!attached_script_table(&state, &node_id, "Game.Mover").contains_key("target"));
}

/// A managed enum's fixed field holds its value, so that is what attaching and
/// choosing a member store, while the Inspector keeps speaking in names.
#[test]
fn a_script_enum_field_holds_the_value_of_the_member_chosen_by_name() {
    let values = [3, 7].map(|value| acacia_api_desc::DescriptorValue(value.into()));
    let (mut state, node_id) = world_with_field_script(
        "Game.Mover",
        vec![field_with_default(
            "mode",
            FieldType::Enum {
                variants: vec!["Idle".to_string(), "Run".to_string()],
                values: values.to_vec(),
            },
            3,
        )],
    );
    let shown = |state: &EditorState| {
        let node = state.expanded_nodes.iter().find(|node| node.id == node_id).unwrap();
        let rows = state.script_inspector_fields(node);
        let row = rows.iter().find(|row| row.field_key == "mode").unwrap();
        assert_eq!(row.enum_variants, ["Idle", "Run"]);
        row.value.clone()
    };
    let held = |state: &EditorState| {
        let table = attached_script_table(state, &node_id, "Game.Mover");
        let fields = [acacia_script_fields::field_map::FieldEntry {
            type_tag: 1,
            replication: Default::default(),
            ecs_offset: 0,
            name: "mode".to_string(),
            former_names: Vec::new(),
        }];
        let mut blob = [0; 4];
        acacia_script_fields::field_map::try_apply_value_table_to_blob(&table, &fields, &mut blob).unwrap();
        i32::from_le_bytes(blob)
    };

    state.attach_script_to_node(&node_id, "Game.Mover").unwrap();
    assert_eq!(held(&state), 3);
    assert_eq!(shown(&state), "Idle");

    state
        .set_node_script_field(&node_id, "Game.Mover", "mode", "Run")
        .unwrap();
    assert_eq!(held(&state), 7);
    assert_eq!(shown(&state), "Run");

    assert!(
        state
            .set_node_script_field(&node_id, "Game.Mover", "mode", "7")
            .is_err()
    );
}

/// An array script field of an editable element type with a seeded default
/// expands into an `array-header` row plus one editable element row per
/// stored value, keyed `name[i]`, exactly like a component array — and the
/// seeded defaults round-trip into the element rows.
#[test]
fn script_array_field_expands_into_header_and_element_rows() {
    let (mut state, node_id) = world_with_field_script(
        "Game.Mover",
        vec![field_with_default(
            "tags",
            FieldType::Array {
                element: Box::new(FieldType::String),
            },
            serde_json::json!(["alpha", "beta"]),
        )],
    );
    state.attach_script_to_node(&node_id, "Game.Mover").unwrap();

    let node = state.expanded_nodes.iter().find(|n| n.id == node_id).unwrap();
    let rows = state.script_inspector_fields(node);
    let row = |label: &str| {
        rows.iter()
            .find(|f| f.group == "Game.Mover" && f.name == label)
            .unwrap_or_else(|| panic!("missing Game.Mover/{label} row"))
    };

    let header = row("tags");
    assert_eq!(header.editor_kind, "array-header");
    assert!(header.editable);
    assert!(header.is_script);
    assert_eq!(header.field_key, "tags");
    assert_eq!(header.value, "2");
    assert_eq!(header.array_index, -1);

    for (index, expected) in ["alpha", "beta"].iter().enumerate() {
        let element = row(&format!("[{index}]"));
        assert_eq!(element.editor_kind, "text");
        assert!(element.editable);
        assert!(element.is_script);
        assert_eq!(element.field_key, format!("tags[{index}]"));
        assert_eq!(element.value, *expected);
        assert_eq!(element.array_index, index as i32);
    }
}

/// A typed element kind (Vec3) drives the element row's widget through the
/// shared descriptor plumbing, so script element rows render the same widget
/// as a top-level field of that type.
#[test]
fn script_array_element_row_uses_the_element_kind_widget() {
    let (mut state, node_id) = world_with_field_script(
        "Game.Mover",
        vec![field_with_default(
            "waypoints",
            FieldType::Array {
                element: Box::new(FieldType::Vec3),
            },
            serde_json::json!([[1.0, 2.0, 3.0]]),
        )],
    );
    state.attach_script_to_node(&node_id, "Game.Mover").unwrap();

    let node = state.expanded_nodes.iter().find(|n| n.id == node_id).unwrap();
    let rows = state.script_inspector_fields(node);
    let element = rows
        .iter()
        .find(|f| f.field_key == "waypoints[0]")
        .expect("waypoints[0] row");
    assert_eq!(element.editor_kind, "vec3");
    assert_eq!(element.value, "1.000, 2.000, 3.000");
    assert!(element.is_script);
}

/// Editing a script array element through the `name[i]` path writes the typed
/// value through the same descriptor-driven parse component fields use, and
/// the edit is undoable.
#[test]
fn set_script_array_element_writes_through_path_and_is_undoable() {
    let (mut state, node_id) = world_with_field_script(
        "Game.Mover",
        vec![field_with_default(
            "scores",
            FieldType::Array {
                element: Box::new(FieldType::I32),
            },
            serde_json::json!([1, 2, 3]),
        )],
    );
    state.attach_script_to_node(&node_id, "Game.Mover").unwrap();

    state
        .set_node_script_field(&node_id, "Game.Mover", "scores[1]", "42")
        .unwrap();
    assert_eq!(
        attached_script_table(&state, &node_id, "Game.Mover").get("scores"),
        Some(&acacia_binary::Value::Array(vec![
            acacia_binary::Value::Integer(1),
            acacia_binary::Value::Integer(42),
            acacia_binary::Value::Integer(3),
        ]))
    );

    state.undo();
    assert_eq!(
        attached_script_table(&state, &node_id, "Game.Mover").get("scores"),
        Some(&acacia_binary::Value::Array(vec![
            acacia_binary::Value::Integer(1),
            acacia_binary::Value::Integer(2),
            acacia_binary::Value::Integer(3),
        ]))
    );
}

/// Inserting appends the element type's default; an absent (default-less)
/// array field is materialized empty on the first insert.
#[test]
fn script_array_insert_appends_element_default_and_materializes_absent_field() {
    let (mut state, node_id) = world_with_field_script(
        "Game.Mover",
        // No default: the array key is omitted from the seeded table.
        vec![acacia_api_desc::field_descriptor!(
            "scores",
            "scores",
            FieldType::Array {
                element: Box::new(FieldType::I32),
            },
        )],
    );
    state.attach_script_to_node(&node_id, "Game.Mover").unwrap();
    assert!(
        !attached_script_table(&state, &node_id, "Game.Mover").contains_key("scores"),
        "default-less array field is omitted from the seeded table"
    );

    state
        .mutate_node_script_array(&node_id, "Game.Mover", "scores", ComponentArrayOp::Insert)
        .unwrap();
    assert_eq!(
        attached_script_table(&state, &node_id, "Game.Mover").get("scores"),
        Some(&acacia_binary::Value::Array(vec![acacia_binary::Value::Integer(0)])),
        "insert materializes the array and appends the I32 default"
    );

    state.undo();
    assert!(
        !attached_script_table(&state, &node_id, "Game.Mover").contains_key("scores"),
        "undo reverts the materialized array entirely"
    );
}

/// Removing deletes the addressed index; an out-of-range index is rejected
/// cleanly without mutating.
#[test]
fn script_array_remove_deletes_index_and_rejects_out_of_range() {
    let (mut state, node_id) = world_with_field_script(
        "Game.Mover",
        vec![field_with_default(
            "scores",
            FieldType::Array {
                element: Box::new(FieldType::I32),
            },
            serde_json::json!([10, 20, 30]),
        )],
    );
    state.attach_script_to_node(&node_id, "Game.Mover").unwrap();

    state
        .mutate_node_script_array(&node_id, "Game.Mover", "scores", ComponentArrayOp::Remove(1))
        .unwrap();
    assert_eq!(
        attached_script_table(&state, &node_id, "Game.Mover").get("scores"),
        Some(&acacia_binary::Value::Array(vec![
            acacia_binary::Value::Integer(10),
            acacia_binary::Value::Integer(30),
        ]))
    );

    let err = state
        .mutate_node_script_array(&node_id, "Game.Mover", "scores", ComponentArrayOp::Remove(9))
        .unwrap_err();
    assert!(
        matches!(err, EditorStateError::InvalidComponentInput { .. }),
        "out-of-range remove is rejected cleanly, got {err:?}"
    );
    assert_eq!(
        attached_script_table(&state, &node_id, "Game.Mover").get("scores"),
        Some(&acacia_binary::Value::Array(vec![
            acacia_binary::Value::Integer(10),
            acacia_binary::Value::Integer(30),
        ])),
        "the rejected remove left the array unchanged"
    );
}

/// The selected-node convenience wrapper edits the current selection's script
/// array, matching the component wrapper's behaviour.
#[test]
fn mutate_selected_node_script_array_targets_the_selection() {
    let (mut state, node_id) = world_with_field_script(
        "Game.Mover",
        vec![field_with_default(
            "scores",
            FieldType::Array {
                element: Box::new(FieldType::I32),
            },
            serde_json::json!([7]),
        )],
    );
    state.attach_script_to_node(&node_id, "Game.Mover").unwrap();
    state.select_node(&node_id);

    state
        .mutate_selected_node_script_array("Game.Mover", "scores", ComponentArrayOp::Insert)
        .unwrap();
    assert_eq!(
        attached_script_table(&state, &node_id, "Game.Mover").get("scores"),
        Some(&acacia_binary::Value::Array(vec![
            acacia_binary::Value::Integer(7),
            acacia_binary::Value::Integer(0),
        ]))
    );
}

/// A seeded array default and the subsequent element edits round-trip
/// through `to_node_file`, so the node-file TOML written for a save carries
/// the edited array.
#[test]
fn script_array_edit_round_trips_to_node_file() {
    let (mut state, node_id) = world_with_field_script(
        "Game.Mover",
        vec![field_with_default(
            "scores",
            FieldType::Array {
                element: Box::new(FieldType::I32),
            },
            serde_json::json!([1, 2]),
        )],
    );
    state.attach_script_to_node(&node_id, "Game.Mover").unwrap();
    state
        .set_node_script_field(&node_id, "Game.Mover", "scores[0]", "9")
        .unwrap();
    state
        .mutate_node_script_array(&node_id, "Game.Mover", "scores", ComponentArrayOp::Insert)
        .unwrap();

    let node_file = state.to_node_file().unwrap();
    let stored = node_file.nodes[0]
        .scripts
        .get("Game.Mover")
        .and_then(acacia_binary::Value::as_table)
        .and_then(|table| table.get("scores"))
        .and_then(acacia_binary::Value::as_array)
        .unwrap();
    assert_eq!(
        stored,
        &vec![
            acacia_binary::Value::Integer(9),
            acacia_binary::Value::Integer(2),
            acacia_binary::Value::Integer(0),
        ]
    );
}

/// An array of an element kind the inspector cannot edit inline (here a
/// nested array) degrades to the single read-only summary row and emits no
/// element rows — it never expands and never crashes.
#[test]
fn script_array_of_unsupported_element_kind_degrades_to_read_only_row() {
    let (mut state, node_id) = world_with_field_script(
        "Game.Mover",
        vec![acacia_api_desc::field_descriptor!(
            "grid",
            "grid",
            FieldType::Array {
                element: Box::new(FieldType::Array {
                    element: Box::new(FieldType::I32),
                }),
            },
        )],
    );
    state.attach_script_to_node(&node_id, "Game.Mover").unwrap();

    let node = state.expanded_nodes.iter().find(|n| n.id == node_id).unwrap();
    let rows = state.script_inspector_fields(node);
    let grid = rows.iter().find(|f| f.field_key == "grid").expect("grid row present");
    assert_eq!(grid.editor_kind, "none");
    assert!(!grid.editable);
    assert!(
        !rows.iter().any(|f| f.field_key == "grid[0]" || f.name == "[0]"),
        "unsupported-element arrays emit no element rows"
    );
}

/// A script-array mutation against a script that is not in the manifest is
/// rejected cleanly (the element type cannot be resolved).
#[test]
fn script_array_mutation_without_manifest_is_rejected() {
    let (mut state, node_id) = world_with_field_script(
        "Game.Mover",
        vec![field_with_default(
            "scores",
            FieldType::Array {
                element: Box::new(FieldType::I32),
            },
            serde_json::json!([1]),
        )],
    );
    state.attach_script_to_node(&node_id, "Game.Mover").unwrap();
    // Drop the manifest so the script no longer resolves to a descriptor.
    state.set_script_behavior_manifest(Vec::new(), None);

    let err = state
        .mutate_node_script_array(&node_id, "Game.Mover", "scores", ComponentArrayOp::Insert)
        .unwrap_err();
    assert!(
        matches!(err, EditorStateError::InvalidComponentInput { .. }),
        "manifest-less array mutation is rejected cleanly, got {err:?}"
    );
}

#[test]
fn script_without_manifest_entry_shows_non_blocking_notice() {
    // Attach a manifest-backed script, then drop the manifest so the attached
    // script no longer resolves (mirrors a renamed/not-yet-rebuilt script).
    let (mut state, node_id) =
        world_with_field_script("Game.Mover", vec![field_with_default("speed", FieldType::F32, 1.0_f64)]);
    state.attach_script_to_node(&node_id, "Game.Mover").unwrap();
    state.set_script_behavior_manifest(Vec::new(), None);

    let node = state.expanded_nodes.iter().find(|n| n.id == node_id).unwrap();
    let rows = state.script_inspector_fields(node);

    // The section still renders (header present) plus a read-only notice row,
    // and the previously seeded value survives as a raw fallback row.
    assert!(rows.iter().any(|f| f.name == "Script"));
    assert!(
        rows.iter().any(|f| f.name.contains("not in manifest") && !f.editable),
        "missing-manifest notice row is present and read-only"
    );
    assert!(
        rows.iter().any(|f| f.name == "speed"),
        "raw stored value still shows as a fallback row"
    );
}

/// Regression: attaching a native component must seed its real defaults. A
/// bool field carrying `default_value = true` (harvested from the
/// registry's `default_fn`) writes `Boolean(true)` into the node's
/// component table; a bool field WITHOUT a `default_value` is one the
/// component leaves unset, so nothing is written for it.
#[test]
fn attach_component_seeds_bool_defaults_from_descriptor() {
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.DefaultedSample").unwrap(),
        "DefaultedSample",
        "Defaulted Sample",
        ComponentCategory::Custom("test".to_string()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    let mut enabled = acacia_api_desc::field_descriptor!("Enabled", "Enabled", FieldType::Bool);
    enabled.default_value = Some(DescriptorValue::new(true));
    descriptor.fields.push(enabled);
    // No default_value: unset, not false.
    descriptor
        .fields
        .push(acacia_api_desc::field_descriptor!("Hidden", "Hidden", FieldType::Bool));
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(descriptor);

    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_component_manifest(manifest);
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(node_id.clone(), "Player")]);

    state.attach_component_to_node(&node_id, "DefaultedSample").unwrap();

    let node_file = state.to_node_file().unwrap();
    let table = node_file.nodes[0]
        .components
        .get("DefaultedSample")
        .and_then(acacia_binary::Value::as_table)
        .expect("component table");
    assert_eq!(table.get("Enabled"), Some(&acacia_binary::Value::Boolean(true)));
    assert_eq!(table.get("Hidden"), None);
}

#[test]
fn u64_fields_are_exact_across_their_whole_range_in_scripts_and_components() {
    let above_i64 = (i64::MAX as u64 + 1).to_string();
    let max_u64 = u64::MAX.to_string();

    let mut script_seed = acacia_api_desc::field_descriptor!("Seed", "Seed", FieldType::U64);
    script_seed.default_value = Some(DescriptorValue::new(serde_json::json!(u64::MAX)));
    let mut ranged = acacia_api_desc::field_descriptor!("Capped", "Capped", FieldType::U64);
    ranged.attributes.push(acacia_api_desc::FieldAttribute {
        name: "Range".to_string(),
        arguments: serde_json::json!({ "min": 0.0, "max": 100.0 }),
    });
    let (mut state, node_id) = world_with_field_script("Game.Seeder", vec![script_seed, ranged]);

    let mut comp_desc = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.U64Comp").unwrap(),
        "U64Comp",
        "U64 Comp",
        ComponentCategory::Custom("test".to_string()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    let mut comp_seed = acacia_api_desc::field_descriptor!("Seed", "Seed", FieldType::U64);
    comp_seed.default_value = Some(DescriptorValue::new(serde_json::json!(max_u64)));
    comp_desc.fields.push(comp_seed);
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(comp_desc);
    state.set_component_manifest(manifest);

    state.attach_script_to_node(&node_id, "Game.Seeder").unwrap();
    state.attach_component_to_node(&node_id, "U64Comp").unwrap();
    state.select_node(&node_id);

    let snapshot = state.snapshot();
    let seed_row = snapshot
        .inspector_sections
        .iter()
        .flat_map(|section| &section.fields)
        .find(|field| field.component == "Game.Seeder" && field.field_key == "Seed")
        .expect("script Seed row");
    assert_eq!(seed_row.value, max_u64);
    assert_eq!(seed_row.raw_value, max_u64);

    let comp_row = snapshot
        .inspector_sections
        .iter()
        .flat_map(|section| &section.fields)
        .find(|field| field.component == "U64Comp" && field.field_key == "Seed")
        .expect("component Seed row");
    assert_eq!(comp_row.value, max_u64);
    assert_eq!(comp_row.raw_value, max_u64);

    state
        .set_selected_node_script_field("Game.Seeder", "Seed", &above_i64)
        .unwrap();
    state
        .set_selected_node_script_field("Game.Seeder", "Capped", &max_u64)
        .unwrap();
    state
        .set_selected_node_component_field("U64Comp", "Seed", &above_i64)
        .unwrap();

    for bad in ["-1", "18446744073709551616"] {
        let err = state
            .set_selected_node_script_field("Game.Seeder", "Seed", bad)
            .unwrap_err()
            .to_string();
        assert!(err.contains("from 0 to 18446744073709551615"), "{bad}: {err}");
    }

    let node_file = state.to_node_file().unwrap();
    let toml = acacia_node::save::to_toml_string(&node_file).unwrap();
    let parsed = acacia_node::parse_node_file(&toml).unwrap();
    assert_eq!(
        parsed.nodes[0].scripts["Game.Seeder"]["Seed"],
        acacia_binary::Value::String(above_i64.clone())
    );
    assert_eq!(
        parsed.nodes[0].scripts["Game.Seeder"]["Capped"],
        acacia_binary::Value::Integer(100)
    );
    assert_eq!(
        parsed.nodes[0].components["U64Comp"]["Seed"],
        acacia_binary::Value::String(above_i64)
    );
}

#[test]
fn float_fields_with_json_default_above_i64_max_stay_floats_not_strings() {
    let huge: u64 = 10_000_000_000_000_000_000;
    let default = DescriptorValue::new(serde_json::json!(huge));

    let mut script_f32 = acacia_api_desc::field_descriptor!("BigF32", "Big F32", FieldType::F32);
    script_f32.default_value = Some(default.clone());
    let mut script_f64 = acacia_api_desc::field_descriptor!("BigF64", "Big F64", FieldType::F64);
    script_f64.default_value = Some(default.clone());
    let (mut state, node_id) = world_with_field_script("Game.HugeFloats", vec![script_f32, script_f64]);

    let mut comp_desc = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.HugeFloatComp").unwrap(),
        "HugeFloatComp",
        "Huge Float Comp",
        ComponentCategory::Custom("test".to_string()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    let mut comp_f32 = acacia_api_desc::field_descriptor!("BigF32", "Big F32", FieldType::F32);
    comp_f32.default_value = Some(default.clone());
    let mut comp_f64 = acacia_api_desc::field_descriptor!("BigF64", "Big F64", FieldType::F64);
    comp_f64.default_value = Some(default.clone());
    comp_desc.fields.push(comp_f32);
    comp_desc.fields.push(comp_f64);
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(comp_desc);
    state.set_component_manifest(manifest);

    state.attach_script_to_node(&node_id, "Game.HugeFloats").unwrap();
    state.attach_component_to_node(&node_id, "HugeFloatComp").unwrap();

    let node = state.nodes.iter().find(|node| node.id == node_id).unwrap();
    for (label, table) in [
        (
            "script",
            node.scripts
                .get("Game.HugeFloats")
                .and_then(acacia_binary::Value::as_table)
                .expect("script table"),
        ),
        (
            "component",
            node.components
                .get("HugeFloatComp")
                .and_then(acacia_binary::Value::as_table)
                .expect("component table"),
        ),
    ] {
        assert!(
            matches!(table.get("BigF32"), Some(acacia_binary::Value::Float(_))),
            "{label} BigF32 stored as {:?}",
            table.get("BigF32")
        );
        assert!(
            matches!(table.get("BigF64"), Some(acacia_binary::Value::Float(_))),
            "{label} BigF64 stored as {:?}",
            table.get("BigF64")
        );
    }

    assert_eq!(
        crate::state::raw_number_field(&FieldType::F32, None, Some(&default)),
        (huge as f32).to_string()
    );
    assert_eq!(
        crate::state::raw_number_field(&FieldType::F64, None, Some(&default)),
        (huge as f64).to_string()
    );
}
