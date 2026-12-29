use super::*;

#[test]
fn inspector_lock_keeps_target_when_selection_changes() {
    let a = Uuid::new_v4().to_string();
    let b = Uuid::new_v4().to_string();
    let mut state = EditorState::default();
    state.set_nodes(vec![Node::new(a.clone(), "A"), Node::new(b.clone(), "B")]);

    state.select_node(&a);
    state.set_inspector_locked(true);
    state.select_node(&b);

    let snapshot = state.snapshot();
    assert_eq!(snapshot.selected_node_id, b);
    assert_eq!(snapshot.selected_node_name, "B");
    assert_eq!(snapshot.inspector_target_id, a);
    assert_eq!(snapshot.inspector_target_type, "node");
    assert_eq!(snapshot.inspector_selection_count, 1);
    assert!(snapshot.inspector_locked);
    assert!(
        snapshot.inspector_fields.iter().any(|field| {
            field.group == "Node" && field.name == "Id" && field.value == snapshot.inspector_target_id
        })
    );
}

#[test]
fn locked_inspector_script_edit_targets_locked_node_without_selecting_it() {
    let a = Uuid::new_v4().to_string();
    let b = Uuid::new_v4().to_string();
    let mut state = EditorState::default();
    state.set_nodes(vec![scripted_node(&a), Node::new(b.clone(), "B")]);

    state.select_node(&a);
    state.set_inspector_locked(true);
    state.select_node(&b);
    state
        .set_node_script_field(&a, "PlayerController", "lives", "7")
        .unwrap();

    let snapshot = state.snapshot();
    assert_eq!(snapshot.selected_node_id, b);
    assert_eq!(snapshot.inspector_target_id, a);
    let scripted = snapshot
        .nodes
        .iter()
        .find(|node| node.id == snapshot.inspector_target_id)
        .unwrap();
    assert_eq!(
        scripted
            .scripts
            .get("PlayerController")
            .and_then(acacia_binary::Value::as_table)
            .and_then(|table| table.get("lives"))
            .and_then(acacia_binary::Value::as_integer),
        Some(7)
    );
}

#[test]
fn editor_kind_for_script_value_maps_each_base_type() {
    assert_eq!(
        editor_kind_for_script_value(&acacia_binary::Value::Boolean(true)),
        ("bool", true)
    );
    assert_eq!(
        editor_kind_for_script_value(&acacia_binary::Value::Integer(1)),
        ("text", true)
    );
    assert_eq!(
        editor_kind_for_script_value(&acacia_binary::Value::Float(1.0)),
        ("text", true)
    );
    assert_eq!(
        editor_kind_for_script_value(&acacia_binary::Value::String("x".to_string())),
        ("text", true)
    );
    assert_eq!(
        editor_kind_for_script_value(&acacia_binary::Value::Array(vec![
            acacia_binary::Value::Integer(1),
            acacia_binary::Value::Integer(2),
        ])),
        ("vec2", true)
    );
    assert_eq!(
        editor_kind_for_script_value(&acacia_binary::Value::Array(vec![
            acacia_binary::Value::Float(1.0),
            acacia_binary::Value::Float(2.0),
        ])),
        ("vec2", true)
    );
    assert_eq!(
        editor_kind_for_script_value(&acacia_binary::Value::Array(vec![
            acacia_binary::Value::Float(1.0),
            acacia_binary::Value::Float(2.0),
            acacia_binary::Value::Float(3.0),
        ])),
        ("vec3", true)
    );
    assert_eq!(
        editor_kind_for_script_value(&acacia_binary::Value::Array(vec![
            acacia_binary::Value::Float(1.0),
            acacia_binary::Value::Float(2.0),
            acacia_binary::Value::Float(3.0),
            acacia_binary::Value::Float(4.0),
        ])),
        ("vec4", true)
    );
    assert_eq!(
        editor_kind_for_script_value(&acacia_binary::Value::Array(Vec::new())),
        ("none", false)
    );
    assert_eq!(
        editor_kind_for_script_value(&acacia_binary::Value::Array(vec![acacia_binary::Value::String(
            "a".to_string()
        ),])),
        ("none", false)
    );
    assert_eq!(
        editor_kind_for_script_value(&acacia_binary::Value::Array(vec![
            acacia_binary::Value::Integer(1),
            acacia_binary::Value::String("two".to_string()),
        ])),
        ("none", false)
    );
    assert_eq!(
        editor_kind_for_script_value(&acacia_binary::Value::Table(acacia_binary::Table::new())),
        ("none", false)
    );
}

#[test]
fn editor_kind_for_field_maps_integers_by_signedness() {
    // Unsigned integers render through the digit-only integer widget; signed
    // integers stay on the free-text field so a leading minus is typeable.
    let kind = |ty: &FieldType| editor_kind_for_field(ty).0;
    assert_eq!(kind(&FieldType::U32), "int");
    assert_eq!(kind(&FieldType::U64), "int");
    assert_eq!(kind(&FieldType::I32), "text");
    assert_eq!(kind(&FieldType::I64), "text");
    // Floats and strings are unchanged.
    assert_eq!(kind(&FieldType::F32), "text");
    assert_eq!(kind(&FieldType::F64), "text");
    assert_eq!(kind(&FieldType::String), "text");
    // Every integer kind stays editable.
    assert!(editor_kind_for_field(&FieldType::U32).2);
    assert!(editor_kind_for_field(&FieldType::I32).2);
}

#[test]
fn flags_attributed_u32_maps_to_layer_mask_kind() {
    // A bare `U32` is the digit-only integer field; the SAME `U32` carrying
    // the `Flags` marker becomes the layer-mask checklist. A non-U32 field
    // with a stray `Flags` attribute is not a mask and is left to its type.
    let plain = acacia_api_desc::field_descriptor!("count", "Count", FieldType::U32);
    assert_eq!(editor_kind_for_descriptor_field(&plain).0, "int");

    let mut mask = acacia_api_desc::field_descriptor!("layers", "Layers", FieldType::U32);
    mask.attributes
        .push(acacia_api_desc::FieldAttribute::marker("RenderLayers"));
    assert_eq!(editor_kind_for_descriptor_field(&mask).0, "flags");
    assert!(editor_kind_for_descriptor_field(&mask).2, "mask stays editable");

    let mut not_a_mask = acacia_api_desc::field_descriptor!("name", "Name", FieldType::String);
    not_a_mask
        .attributes
        .push(acacia_api_desc::FieldAttribute::marker("RenderLayers"));
    assert_eq!(editor_kind_for_descriptor_field(&not_a_mask).0, "text");
}

#[test]
fn flags_attribute_names_reads_marker_and_explicit_names() {
    // A bare marker yields an empty names list (the inspector falls back to
    // project-authored layer names); an explicit `[Flags(names: [...])]` field
    // surfaces its names. A field with no `Flags` attribute yields `None`.
    let mut marker = acacia_api_desc::field_descriptor!("bits", "Bits", FieldType::U32);
    marker
        .attributes
        .push(acacia_api_desc::FieldAttribute::marker("RenderLayers"));
    assert_eq!(flags_attribute_names(&marker), Some(Vec::new()));

    let mut named = acacia_api_desc::field_descriptor!("bits", "Bits", FieldType::U32);
    named.attributes.push(acacia_api_desc::FieldAttribute {
        name: "Flags".to_string(),
        arguments: serde_json::json!({ "names": ["A", "B"] }),
    });
    assert_eq!(
        flags_attribute_names(&named),
        Some(vec!["A".to_string(), "B".to_string()])
    );

    let plain = acacia_api_desc::field_descriptor!("count", "Count", FieldType::U32);
    assert_eq!(flags_attribute_names(&plain), None);
}

#[test]
fn custom_inspector_attribute_keeps_the_default_row() {
    // A project's own InspectorAttribute subclass reaches the descriptor by
    // its key. The field reports it and keeps the row its type and engine
    // attributes give it.
    let slider = "script://GameAssembly/MyGame.RangeSliderAttribute";
    let secret = "script://GameAssembly/MyGame.SecretAttribute";
    let mut field = acacia_api_desc::field_descriptor!("layers", "Layers", FieldType::U32);
    field.attributes.push(acacia_api_desc::FieldAttribute {
        name: slider.to_string(),
        arguments: serde_json::json!({ "min": 0.0, "max": 90.0 }),
    });
    field.attributes.push(acacia_api_desc::FieldAttribute::marker("Flags"));
    field.attributes.push(acacia_api_desc::FieldAttribute::marker(secret));
    assert_eq!(inspector_attribute_keys(&field).collect::<Vec<_>>(), [slider, secret]);
    assert_eq!(editor_kind_for_descriptor_field(&field).0, "flags");

    let plain = acacia_api_desc::field_descriptor!("speed", "Speed", FieldType::F32);
    assert_eq!(inspector_attribute_keys(&plain).count(), 0);
}

#[test]
fn layer_mask_summary_formats_none_all_single_and_overflow() {
    let names = vec![
        "Default".to_string(),
        "".to_string(),
        "Enemy".to_string(),
        "UI".to_string(),
    ];
    assert_eq!(format_layer_mask_summary(0, &names), "None");
    assert_eq!(format_layer_mask_summary(u32::MAX, &names), "All");
    // Exactly one bit -> that layer's name.
    assert_eq!(format_layer_mask_summary(0b1, &names), "Default");
    // An unnamed single bit falls back to "Layer N".
    assert_eq!(format_layer_mask_summary(0b10, &names), "Layer 1");
    // First set layer plus an overflow count for the rest. bits 0,2,3 set.
    assert_eq!(format_layer_mask_summary(0b1101, &names), "Default (+2)");
}

#[test]
fn resolve_layer_names_prefers_authored_then_attribute_then_fallback() {
    let temp = tempfile::tempdir().unwrap();
    let settings_dir = temp.path().join("settings/project");
    std::fs::create_dir_all(&settings_dir).unwrap();
    // Authored slots: 0 = "Default", 2 = "Enemy"; slot 1 is left blank.
    std::fs::write(
        settings_dir.join("render_layers.acaciadata"),
        "layer_names = \"Default,,Enemy\"\n",
    )
    .unwrap();

    // Attribute names cover slots 1 and 3 (and would lose to an authored slot).
    let attribute = vec![
        "AttrZero".to_string(),
        "AttrOne".to_string(),
        "AttrTwo".to_string(),
        "AttrThree".to_string(),
    ];
    let mut field = acacia_api_desc::field_descriptor!("mask", "Mask", FieldType::U32);
    field.attributes.push(acacia_api_desc::FieldAttribute {
        name: "RenderLayers".into(),
        arguments: serde_json::json!({ "names": attribute }),
    });
    let names = resolve_layer_names(temp.path(), &field);
    assert_eq!(names.len(), LAYER_COUNT);
    // Authored wins where present.
    assert_eq!(names[0], "Default");
    assert_eq!(names[2], "Enemy");
    // Blank authored slot falls to the attribute name.
    assert_eq!(names[1], "AttrOne");
    // No authored, no attribute -> "Layer N".
    assert_eq!(names[3], "AttrThree");
    assert_eq!(names[4], "Layer 4");
    assert_eq!(names[31], "Layer 31");
}

#[test]
fn resolve_layer_names_falls_back_fully_without_layers_file() {
    // With no `render_layers.acaciadata` and no attribute names, every slot is the
    // generic "Layer N" so the checklist is still usable.
    let temp = tempfile::tempdir().unwrap();
    let mut field = acacia_api_desc::field_descriptor!("mask", "Mask", FieldType::U32);
    field
        .attributes
        .push(acacia_api_desc::FieldAttribute::marker("PhysicsLayers"));
    let names = resolve_layer_names(temp.path(), &field);
    assert_eq!(names.len(), LAYER_COUNT);
    assert_eq!(names[0], "Layer 0");
    assert_eq!(names[31], "Layer 31");
}

#[test]
fn flags_component_field_reaches_inspector_as_layer_mask_with_names() {
    // End-to-end: a `Flags`-attributed U32 component field surfaces in the
    // inspector as a "flags" row whose value is the raw mask and whose
    // `enum_variants` are the resolved layer names; a sibling plain U32 stays
    // an "int" row.
    let temp = tempfile::tempdir().unwrap();
    let settings_dir = temp.path().join("settings/project");
    std::fs::create_dir_all(&settings_dir).unwrap();
    std::fs::write(
        settings_dir.join("render_layers.acaciadata"),
        "layer_names = \"Default,Player,Enemy\"\n",
    )
    .unwrap();

    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.MaskSample").unwrap(),
        "MaskSample",
        "Mask Sample",
        ComponentCategory::Custom("test".to_string()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    let mut layers = acacia_api_desc::field_descriptor!("layers", "Layers", FieldType::U32);
    layers
        .attributes
        .push(acacia_api_desc::FieldAttribute::marker("RenderLayers"));
    descriptor.fields.push(layers);
    descriptor
        .fields
        .push(acacia_api_desc::field_descriptor!("count", "Count", FieldType::U32));
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(descriptor);

    let mut node = Node::new("mask-node", "Masked");
    let mut table = acacia_binary::Table::new();
    // bits 0 and 2 -> Default + Enemy.
    table.insert("layers".to_string(), acacia_binary::Value::Integer(0b101));
    table.insert("count".to_string(), acacia_binary::Value::Integer(7));
    node.components
        .insert("MaskSample".to_string(), acacia_binary::Value::Table(table));

    let mut state = EditorState::default();
    state.set_project("Sample", temp.path().to_string_lossy().to_string(), "ready");
    state.set_component_manifest(manifest);
    state.set_nodes(vec![node]);
    state.select_node("mask-node");

    let snapshot = state.snapshot();
    let mask_row = snapshot
        .inspector_fields
        .iter()
        .find(|field| field.field_key == "layers")
        .expect("layers row present");
    assert_eq!(mask_row.editor_kind, "flags");
    // The raw mask travels in `value`; the shell decodes the summary.
    assert_eq!(mask_row.value, "5");
    // Resolved 32-slot name list, authored names first then "Layer N".
    assert_eq!(mask_row.enum_variants.len(), LAYER_COUNT);
    assert_eq!(mask_row.enum_variants[0], "Default");
    assert_eq!(mask_row.enum_variants[2], "Enemy");
    assert_eq!(mask_row.enum_variants[3], "Layer 3");

    // A plain U32 sibling stays the digit-only integer field.
    let count_row = snapshot
        .inspector_fields
        .iter()
        .find(|field| field.field_key == "count")
        .expect("count row present");
    assert_eq!(count_row.editor_kind, "int");
    assert!(count_row.enum_variants.is_empty());
}

#[test]
fn unsigned_field_round_trips_through_format_and_parse_as_integer() {
    // The integer widget commits plain text; the parse path must keep it a
    // whole number, reject a fractional value, and the formatter must print
    // it back without a decimal point.
    let stored = parse_component_field_value(&FieldType::U32, "42", "C", "f").expect("whole number parses");
    assert_eq!(stored, acacia_binary::Value::Integer(42));
    assert_eq!(format_component_value(&FieldType::U32, &stored), "42");
    assert!(
        parse_component_field_value(&FieldType::U32, "3.5", "C", "f").is_err(),
        "a fractional value is rejected for an unsigned field"
    );
    // A signed integer still parses (and keeps its sign) through the text path.
    let signed = parse_component_field_value(&FieldType::I32, "-7", "C", "f").expect("negative whole number parses");
    assert_eq!(signed, acacia_binary::Value::Integer(-7));
    assert_eq!(format_component_value(&FieldType::I32, &signed), "-7");
}

#[test]
fn thirty_two_bit_fields_refuse_whole_numbers_outside_their_range() {
    for (ty, refused, bounds) in [
        (
            FieldType::I32,
            ["3000000000", "-2147483649"],
            ["-2147483648", "2147483647"],
        ),
        (FieldType::U32, ["-1", "4294967296"], ["0", "4294967295"]),
    ] {
        for value in refused {
            let message = parse_component_field_value(&ty, value, "C", "f")
                .expect_err(value)
                .to_string();
            let range = format!("from {} to {}", bounds[0], bounds[1]);
            assert!(message.contains(&range), "{value}: {message}");
        }
        for value in bounds {
            assert_eq!(
                parse_component_field_value(&ty, value, "C", "f").unwrap(),
                acacia_binary::Value::Integer(value.parse().unwrap()),
                "{value}"
            );
        }
    }
}

#[test]
fn narrow_integer_fields_refuse_whole_numbers_outside_their_range() {
    let field_type =
        |kind: &str| -> FieldType { serde_json::from_value(serde_json::json!({ "kind": kind })).expect(kind) };
    for (kind, widget, refused, bounds) in [
        ("i8", "text", ["-129", "128", "99999999999999999999"], ["-128", "127"]),
        (
            "i16",
            "text",
            ["-32769", "32768", "-99999999999999999999"],
            ["-32768", "32767"],
        ),
        ("u8", "int", ["-1", "256", "99999999999999999999"], ["0", "255"]),
        ("u16", "int", ["-1", "65536", "99999999999999999999"], ["0", "65535"]),
    ] {
        let ty = field_type(kind);
        assert_eq!(editor_kind_for_field(&ty).0, widget, "{kind}");
        assert!(editor_kind_for_field(&ty).2, "{kind}");
        for value in refused {
            let message = parse_component_field_value(&ty, value, "C", "f")
                .expect_err(value)
                .to_string();
            let range = format!("from {} to {}", bounds[0], bounds[1]);
            assert!(message.contains(&range), "{kind} {value}: {message}");
        }
        for value in bounds {
            let parsed = parse_component_field_value(&ty, value, "C", "f").unwrap();
            assert_eq!(
                parsed,
                acacia_binary::Value::Integer(value.parse().unwrap()),
                "{kind} {value}"
            );
            assert_eq!(format_component_value(&ty, &parsed), value, "{kind} {value}");
        }
    }
}

#[test]
fn f32_backed_fields_refuse_finite_numbers_outside_f32_range() {
    let expected_range = format!("from {:e} to {:e}", f32::MIN, f32::MAX);
    for (ty, refused) in [
        (FieldType::F32, ["1e40", "-1e40"]),
        (FieldType::Vec2, ["1e40, 0", "0, -1e40"]),
        (FieldType::Vec3, ["1e40, 0, 0", "0, -1e40, 0"]),
        (FieldType::Vec4, ["1e40, 0, 0, 0", "0, 0, 0, -1e40"]),
        (FieldType::Quat, ["1e40, 0, 0, 1", "0, 0, -1e40, 1"]),
        (FieldType::Color, ["1e40, 0, 0, 1", "0, -1e40, 0"]),
    ] {
        for value in refused {
            let message = parse_component_field_value(&ty, value, "C", "f")
                .expect_err(&format!("{ty:?} {value} must be refused"))
                .to_string();
            assert!(
                message.contains(&expected_range),
                "{ty:?} {value}: expected '{expected_range}' in '{message}'"
            );
        }
    }
}

#[test]
fn script_inspector_rows_are_typed_and_editable_per_field() {
    let (state, _) = scripted_state();
    let snapshot = state.snapshot();

    let script = script_row(&snapshot, "Script");
    assert_eq!(script.editor_kind, "none");
    assert_eq!(script.value, "PlayerController");
    assert!(!script.editable);
    assert!(script.is_script);
    assert_eq!(script.component, "PlayerController");
    assert!(script.field_key.is_empty());

    let enabled = script_row(&snapshot, "enabled");
    assert_eq!(enabled.editor_kind, "bool");
    assert_eq!(enabled.value, "true");
    assert!(enabled.editable);
    assert!(enabled.is_script);
    assert_eq!(enabled.component, "PlayerController");
    assert_eq!(enabled.field_key, "enabled");

    let lives = script_row(&snapshot, "lives");
    assert_eq!(lives.editor_kind, "text");
    assert_eq!(lives.value, "3");
    assert!(lives.editable);

    let speed = script_row(&snapshot, "speed");
    assert_eq!(speed.editor_kind, "text");
    assert_eq!(speed.value, "2.5");
    assert!(speed.editable);

    let title = script_row(&snapshot, "title");
    assert_eq!(title.editor_kind, "text");
    assert_eq!(title.value, "Hero");
    assert!(title.editable);

    let scores = script_row(&snapshot, "scores");
    assert_eq!(scores.editor_kind, "vec2");
    assert_eq!(scores.value, "1, 2");
    assert!(scores.editable);

    let weights = script_row(&snapshot, "weights");
    assert_eq!(weights.editor_kind, "vec2");
    assert_eq!(weights.value, "0.5, 1.5");
    assert!(weights.editable);

    let tags = script_row(&snapshot, "tags");
    assert_eq!(tags.editor_kind, "none");
    assert_eq!(tags.value, "a, b");
    assert!(!tags.editable);

    let empty = script_row(&snapshot, "empty");
    assert_eq!(empty.editor_kind, "none");
    assert_eq!(empty.value, "");
    assert!(!empty.editable);

    let mixed = script_row(&snapshot, "mixed");
    assert_eq!(mixed.editor_kind, "none");
    assert_eq!(mixed.value, "1, two");
    assert!(!mixed.editable);

    let origin = script_row(&snapshot, "origin");
    assert_eq!(origin.editor_kind, "none");
    assert_eq!(origin.value, "{2 fields}");
    assert!(!origin.editable);

    // Every script row carries the script flag, including the read-only
    // identity row Unity-style script components show above serialized
    // fields.
    assert!(
        snapshot
            .inspector_fields
            .iter()
            .filter(|field| field.group == "PlayerController")
            .all(|field| field.is_script)
    );
}

#[test]
fn script_scalar_edits_round_trip_and_preserve_type() {
    let (mut state, _) = scripted_state();

    state
        .set_selected_node_script_field("PlayerController", "enabled", "false")
        .unwrap();
    state
        .set_selected_node_script_field("PlayerController", "lives", "5")
        .unwrap();
    state
        .set_selected_node_script_field("PlayerController", "speed", "9.25")
        .unwrap();
    state
        .set_selected_node_script_field("PlayerController", "title", "Champion")
        .unwrap();

    let table = state.to_node_file().unwrap().nodes[0]
        .scripts
        .get("PlayerController")
        .and_then(acacia_binary::Value::as_table)
        .cloned()
        .unwrap();
    assert_eq!(table.get("enabled"), Some(&acacia_binary::Value::Boolean(false)));
    assert_eq!(table.get("lives"), Some(&acacia_binary::Value::Integer(5)));
    assert_eq!(table.get("speed"), Some(&acacia_binary::Value::Float(9.25)));
    assert_eq!(
        table.get("title"),
        Some(&acacia_binary::Value::String("Champion".to_string()))
    );

    assert!(state.snapshot().can_undo);
    state.undo();
    assert_eq!(
        state.to_node_file().unwrap().nodes[0]
            .scripts
            .get("PlayerController")
            .and_then(acacia_binary::Value::as_table)
            .and_then(|table| table.get("title")),
        Some(&acacia_binary::Value::String("Hero".to_string()))
    );
}

#[test]
fn script_numeric_array_edits_preserve_element_type() {
    let (mut state, _) = scripted_state();

    state
        .set_selected_node_script_field("PlayerController", "scores", "7, 8, 9")
        .unwrap();
    state
        .set_selected_node_script_field("PlayerController", "weights", "0.25 0.75")
        .unwrap();

    let table = state.to_node_file().unwrap().nodes[0]
        .scripts
        .get("PlayerController")
        .and_then(acacia_binary::Value::as_table)
        .cloned()
        .unwrap();
    assert_eq!(
        table.get("scores"),
        Some(&acacia_binary::Value::Array(vec![
            acacia_binary::Value::Integer(7),
            acacia_binary::Value::Integer(8),
            acacia_binary::Value::Integer(9),
        ]))
    );
    assert_eq!(
        table.get("weights"),
        Some(&acacia_binary::Value::Array(vec![
            acacia_binary::Value::Float(0.25),
            acacia_binary::Value::Float(0.75),
        ]))
    );
}

#[test]
fn script_field_edit_to_current_value_is_noop() {
    let (mut state, _) = scripted_state();

    let result = state.set_selected_node_script_field("PlayerController", "lives", "3");

    assert!(result.is_ok());
    assert!(!state.snapshot().can_undo);
}

#[test]
fn script_field_edit_rejects_invalid_input_without_mutating() {
    let (mut state, _) = scripted_state();

    let bad_bool = state.set_selected_node_script_field("PlayerController", "enabled", "yes");
    assert!(matches!(
        bad_bool,
        Err(EditorStateError::InvalidScriptFieldValue { .. })
    ));
    let bad_int = state.set_selected_node_script_field("PlayerController", "lives", "abc");
    assert!(matches!(bad_int, Err(EditorStateError::InvalidScriptFieldValue { .. })));
    let bad_array = state.set_selected_node_script_field("PlayerController", "scores", "1, x");
    assert!(matches!(
        bad_array,
        Err(EditorStateError::InvalidScriptFieldValue { .. })
    ));
    // Read-only kinds cannot be edited even with otherwise valid-looking text.
    let read_only = state.set_selected_node_script_field("PlayerController", "tags", "c, d");
    assert!(matches!(
        read_only,
        Err(EditorStateError::InvalidScriptFieldValue { .. })
    ));
    // An empty array is read-only too: the parser must agree with the
    // renderer and not treat the vacuous "all integers" case as editable.
    let empty_array = state.set_selected_node_script_field("PlayerController", "empty", "1, 2");
    assert!(matches!(
        empty_array,
        Err(EditorStateError::InvalidScriptFieldValue { .. })
    ));

    assert!(!state.snapshot().can_undo);
    let lives = script_row(&state.snapshot(), "lives").value.clone();
    assert_eq!(lives, "3");
}

#[test]
fn script_field_edit_rejects_unknown_script_and_field() {
    let (mut state, _) = scripted_state();

    let unknown_script = state.set_selected_node_script_field("Missing", "lives", "1");
    assert!(matches!(
        unknown_script,
        Err(EditorStateError::UnknownScript { script }) if script == "Missing"
    ));

    let unknown_field = state.set_selected_node_script_field("PlayerController", "missing", "1");
    assert!(matches!(
        unknown_field,
        Err(EditorStateError::UnknownScriptField { script, field })
            if script == "PlayerController" && field == "missing"
    ));
}

#[test]
fn script_field_edit_without_selection_warns() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);

    let result = state.set_selected_node_script_field("PlayerController", "lives", "1");

    assert!(matches!(result, Err(EditorStateError::NoSelectedNode)));
    assert!(
        state
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| { entry.message.contains("Select a node before editing scripts.") })
    );
}
