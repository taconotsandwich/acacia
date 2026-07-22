use super::*;

/// A node whose TypedSample component carries populated `samples` (Array<F32>)
/// and `waypoints` (Array<Vec3>) arrays.
fn typed_array_node(id: &str) -> Node {
    let mut node = typed_component_node(id);
    let table = node
        .components
        .get_mut("TypedSample")
        .and_then(acacia_binary::Value::as_table_mut)
        .unwrap();
    table.insert(
        "samples".to_string(),
        acacia_binary::Value::Array(vec![
            acacia_binary::Value::Float(0.5),
            acacia_binary::Value::Float(1.5),
            acacia_binary::Value::Float(2.5),
        ]),
    );
    table.insert(
        "waypoints".to_string(),
        acacia_binary::Value::Array(vec![
            acacia_binary::Value::Array(vec![
                acacia_binary::Value::Float(1.0),
                acacia_binary::Value::Float(2.0),
                acacia_binary::Value::Float(3.0),
            ]),
            acacia_binary::Value::Array(vec![
                acacia_binary::Value::Float(4.0),
                acacia_binary::Value::Float(5.0),
                acacia_binary::Value::Float(6.0),
            ]),
        ]),
    );
    node
}

pub(super) fn typed_array_state(node_id: &str) -> EditorState {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_component_manifest(typed_component_manifest());
    state.set_nodes(vec![typed_array_node(node_id)]);
    state.select_node(node_id);
    state
}

#[test]
fn scalar_array_expands_into_header_and_element_rows() {
    let node_id = Uuid::from_u128(0x1).to_string();
    let state = typed_array_state(&node_id);
    let fields = state.snapshot().inspector_fields;
    let typed = |label: &str| {
        fields
            .iter()
            .find(|field| field.group == "Typed Sample" && field.name == label)
            .unwrap_or_else(|| panic!("missing Typed Sample/{label} row"))
    };

    // Header row: count as value, "array-header" kind, editable, field name.
    let header = typed("Samples");
    assert_eq!(header.editor_kind, "array-header");
    assert!(header.editable);
    assert_eq!(header.field_key, "samples");
    assert_eq!(header.value, "3");
    assert_eq!(header.array_index, -1);
    assert_eq!(header.component, "TypedSample");

    // One editable text row per element, keyed `samples[i]`, value formatted
    // like a top-level F32 field.
    for (index, expected) in ["0.500", "1.500", "2.500"].iter().enumerate() {
        let element = typed(&format!("[{index}]"));
        assert_eq!(element.editor_kind, "text");
        assert!(element.editable);
        assert_eq!(element.field_key, format!("samples[{index}]"));
        assert_eq!(element.value, *expected);
        assert_eq!(element.array_index, index as i32);
        assert_eq!(element.component, "TypedSample");
        assert!(!element.is_overridden);
        // A variable-length component array keeps the move/remove structure
        // strip, so its element rows are NOT fixed-size (unlike layer slots).
        assert!(!element.fixed_size);
    }
}

#[test]
fn composite_array_elements_format_like_top_level_fields() {
    let node_id = Uuid::from_u128(0x1).to_string();
    let state = typed_array_state(&node_id);
    let fields = state.snapshot().inspector_fields;

    // Build the same rows a top-level Vec3 field would emit so the element
    // value formatting is verified against the canonical formatter.
    let waypoints: Vec<_> = fields
        .iter()
        .filter(|field| field.field_key.starts_with("waypoints"))
        .collect();
    assert_eq!(waypoints[0].editor_kind, "array-header");
    assert_eq!(waypoints[0].value, "2");

    let first = fields
        .iter()
        .find(|field| field.field_key == "waypoints[0]")
        .unwrap();
    assert_eq!(first.editor_kind, "vec3");
    assert!(first.editable);
    assert_eq!(first.array_index, 0);
    assert_eq!(first.value, "1.000, 2.000, 3.000");
    let second = fields
        .iter()
        .find(|field| field.field_key == "waypoints[1]")
        .unwrap();
    assert_eq!(second.value, "4.000, 5.000, 6.000");
    assert_eq!(second.array_index, 1);
}

#[test]
fn empty_array_emits_only_a_header_row() {
    let node_id = Uuid::from_u128(0x1).to_string();
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_component_manifest(typed_component_manifest());
    // `typed_component_node` stores no `samples` value at all.
    state.set_nodes(vec![typed_component_node(&node_id)]);
    state.select_node(&node_id);

    let fields = state.snapshot().inspector_fields;
    let samples: Vec<_> = fields
        .iter()
        .filter(|field| field.field_key == "samples" || field.name == "[0]")
        .collect();
    assert_eq!(samples.len(), 1, "only the header row is present");
    assert_eq!(samples[0].editor_kind, "array-header");
    assert_eq!(samples[0].value, "0");
}

#[test]
fn instance_member_array_stays_a_single_summary_row() {
    let path = "node_asset://typed";
    let mut state = EditorState::default();
    state.set_component_manifest(typed_component_manifest());
    state
        .node_asset_sources
        .insert(path.to_string(), typed_node_asset_file(100.0));
    attach_world_document(&mut state);
    let id = state.instantiate_node_asset(path, None).unwrap();

    // The instance is a node_asset member (tracked in `expansion`), so its array
    // fields must not expand even though their element type is editable.
    assert!(state.expansion.contains_key(&id));
    let fields = state.snapshot().inspector_fields;
    let samples = fields
        .iter()
        .find(|field| field.field_key == "samples")
        .expect("samples row present");
    assert_eq!(samples.editor_kind, "none");
    assert!(!samples.editable);
    assert!(
        !fields
            .iter()
            .any(|field| field.field_key == "samples[0]" || field.name == "[0]"),
        "instance arrays emit no element rows"
    );
}

#[test]
fn mutate_node_component_array_edits_a_non_selected_node_and_records_undo() {
    let target_id = Uuid::from_u128(0x1).to_string();
    let other_id = Uuid::from_u128(0x2).to_string();
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_component_manifest(typed_component_manifest());
    state.set_nodes(vec![
        typed_array_node(&target_id),
        Node::new(&other_id, "Other"),
    ]);
    // Select a DIFFERENT node; the mutation must target `target_id` directly.
    state.select_node(&other_id);

    let array_len = |state: &EditorState| {
        state
            .nodes
            .iter()
            .find(|node| node.id == target_id)
            .unwrap()
            .components["TypedSample"]
            .as_table()
            .unwrap()["samples"]
            .as_array()
            .unwrap()
            .len()
    };

    assert_eq!(array_len(&state), 3);
    state
        .mutate_node_component_array(
            &target_id,
            "TypedSample",
            "samples",
            ComponentArrayOp::Insert,
        )
        .unwrap();
    assert_eq!(array_len(&state), 4);
    // The selection is untouched by the node-id variant.
    assert_eq!(state.selected_node_id, other_id);
    assert!(state.snapshot().can_undo);

    state
        .mutate_node_component_array(
            &target_id,
            "TypedSample",
            "samples",
            ComponentArrayOp::Remove(0),
        )
        .unwrap();
    assert_eq!(array_len(&state), 3);

    state
        .mutate_node_component_array(
            &target_id,
            "TypedSample",
            "samples",
            ComponentArrayOp::Move { from: 0, to: 2 },
        )
        .unwrap();
    assert_eq!(array_len(&state), 3);

    // Undo unwinds the move, then the remove, then the insert.
    state.undo();
    assert_eq!(array_len(&state), 3);
    state.undo();
    assert_eq!(array_len(&state), 4);
    state.undo();
    assert_eq!(array_len(&state), 3);
}

#[test]
fn reference_collection_mutations_are_canonical_and_atomically_undoable() {
    let (mut state, node_id, _, friendly_id) = graph_reference_component_state();
    state
        .set_node_component_reference_type(&node_id, "Owner", "targets[0]", Some(friendly_id))
        .unwrap();
    let refs_before = state.nodes[0].refs.clone();
    let history_before = state.history.undo_stack.len();

    state
        .mutate_node_component_array(&node_id, "Owner", "targets", ComponentArrayOp::Insert)
        .unwrap();
    assert_eq!(state.history.undo_stack.len(), history_before + 1);
    assert_eq!(state.nodes[0].refs, refs_before);
    assert_eq!(
        state.nodes[0].components["Owner"]["targets"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    state
        .mutate_node_component_array(
            &node_id,
            "Owner",
            "targets",
            ComponentArrayOp::Move { from: 0, to: 1 },
        )
        .unwrap();
    assert_eq!(state.history.undo_stack.len(), history_before + 2);
    assert_eq!(
        state.nodes[0].components["Owner"]["targets"][1].as_integer(),
        Some(2)
    );

    for path in ["list_targets", "dictionary_targets", "aggregate_targets"] {
        let before = state.history.undo_stack.len();
        state
            .mutate_node_component_array(&node_id, "Owner", path, ComponentArrayOp::Insert)
            .unwrap();
        assert_eq!(state.history.undo_stack.len(), before + 1, "{path}");
    }
    state
        .set_node_component_reference_type(&node_id, "Owner", "set_targets[0]", Some(friendly_id))
        .unwrap();
    let before_set_insert = state.history.undo_stack.len();
    state
        .mutate_node_component_array(&node_id, "Owner", "set_targets", ComponentArrayOp::Insert)
        .unwrap();
    assert_eq!(state.history.undo_stack.len(), before_set_insert + 1);

    let owner_type_id = xxhash_rust::xxh64::xxh64(b"Game.Owner", 0);
    let layout = &state.reference_owner_layouts[&owner_type_id];
    let owner = state.nodes[0].components["Owner"].as_table().unwrap();
    for field_name in ["dictionary_targets", "set_targets"] {
        let field = layout
            .dynamic_fields
            .iter()
            .find(|field| field.name == field_name)
            .unwrap();
        let authored = owner.get(field_name).unwrap();
        let bytes = dynamic_value_to_binary(authored, field).unwrap();
        assert_eq!(dynamic_binary_to_value(&bytes, field).unwrap(), *authored);
    }
    assert_eq!(owner["aggregate_targets"].as_array().unwrap().len(), 2);
    state.undo();
    assert_eq!(
        state.nodes[0].components["Owner"]["set_targets"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}
