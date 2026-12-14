use super::*;

#[test]
fn mutate_selected_node_component_array_delegates_to_the_node_variant() {
    let node_id = Uuid::from_u128(0x1).to_string();
    let mut state = typed_array_state(&node_id);

    state
        .mutate_selected_node_component_array("TypedSample", "samples", ComponentArrayOp::Insert)
        .unwrap();
    let header = state
        .snapshot()
        .inspector_fields
        .into_iter()
        .find(|field| field.field_key == "samples")
        .unwrap();
    assert_eq!(header.value, "4", "selected delegation appended an element");
}

#[test]
fn element_edit_is_reflected_in_the_expanded_rows() {
    let node_id = Uuid::from_u128(0x1).to_string();
    let mut state = typed_array_state(&node_id);

    // Edit element 1 through the nested write path on a non-selected-bound
    // call; the next snapshot's `samples[1]` row carries the new value.
    state
        .set_node_component_field(&node_id, "TypedSample", "samples[1]", "9.0")
        .unwrap();
    let element = state
        .snapshot()
        .inspector_fields
        .into_iter()
        .find(|field| field.field_key == "samples[1]")
        .unwrap();
    assert_eq!(element.value, "9.000");
    assert_eq!(element.array_index, 1);
}

#[test]
fn component_field_edit_is_undoable_and_round_trips_to_node_file() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_component_manifest(audio_listener_manifest());
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![audio_listener_node(&node_id)]);
    state.select_node(&node_id);

    state
        .set_selected_node_component_field("AudioListener", "volume", "0.5")
        .unwrap();
    let edited = state.snapshot();
    let volume = edited
        .inspector_fields
        .iter()
        .find(|field| field.group == "Audio Listener" && field.name == "Volume")
        .unwrap();
    assert_eq!(volume.value, "0.500");
    assert!(edited.can_undo);

    let node_file = state.to_node_file().unwrap();
    let stored = node_file.nodes[0]
        .components
        .get("AudioListener")
        .and_then(acacia_binary::Value::as_table)
        .and_then(|table| table.get("volume"))
        .and_then(acacia_binary::Value::as_float)
        .unwrap();
    assert_eq!(stored, 0.5);

    state.undo();
    let restored = state.snapshot();
    let volume = restored
        .inspector_fields
        .iter()
        .find(|field| field.group == "Audio Listener" && field.name == "Volume")
        .unwrap();
    assert_eq!(volume.value, "1.000");
}

#[test]
fn component_field_edit_to_current_value_is_noop() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_component_manifest(audio_listener_manifest());
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![audio_listener_node(&node_id)]);
    state.select_node(&node_id);
    // Selection pushes a command; resetting the nodes clears history (the matching id
    // keeps the selection) so the no-op assertion below is precise.
    state.set_nodes(vec![audio_listener_node(&node_id)]);

    let result = state.set_selected_node_component_field("AudioListener", "volume", "1.0");

    assert!(result.is_ok());
    assert!(!state.snapshot().can_undo);
}

#[test]
fn component_field_edit_rejects_invalid_input_without_mutating() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_component_manifest(audio_listener_manifest());
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![audio_listener_node(&node_id)]);
    state.select_node(&node_id);

    let invalid = state.set_selected_node_component_field("AudioListener", "volume", "abc");
    assert!(matches!(invalid, Err(EditorStateError::InvalidComponentInput { .. })));
    let volume = state
        .snapshot()
        .inspector_fields
        .iter()
        .find(|field| field.group == "Audio Listener" && field.name == "Volume")
        .unwrap()
        .value
        .clone();
    assert_eq!(volume, "1.000");

    let bad_enum = state.set_selected_node_component_field("AudioListener", "mode", "FourD");
    assert!(matches!(bad_enum, Err(EditorStateError::InvalidComponentInput { .. })));

    let unknown_component = state.set_selected_node_component_field("Missing", "volume", "0.5");
    assert!(matches!(
        unknown_component,
        Err(EditorStateError::UnknownComponent(name)) if name == "Missing"
    ));

    let unknown_field = state.set_selected_node_component_field("AudioListener", "missing", "0.5");
    assert!(matches!(
        unknown_field,
        Err(EditorStateError::UnknownComponentField { component, field })
            if component == "AudioListener" && field == "missing"
    ));
}

#[test]
fn component_fields_degrade_to_raw_rows_without_manifest() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![audio_listener_node(&node_id)]);
    state.select_node(&node_id);

    let fields = state.snapshot().inspector_fields;
    let raw = fields
        .iter()
        .find(|field| field.group == "AudioListener" && field.name == "volume")
        .expect("raw component row should be present");
    assert_eq!(raw.value, "1");
}

#[test]
fn format_component_field_treats_nil_asset_id_json_as_empty_and_keeps_non_nil() {
    let ty = FieldType::AssetRef { asset_type: None };
    let nil_default = DescriptorValue::new(acacia_core::AssetId::NIL.to_string());
    assert_eq!(format_component_field(&ty, None, Some(&nil_default)), "");
    let valid_id = "11111111-1111-1111-1111-111111111111";
    let valid_default = DescriptorValue::new(valid_id);
    assert_eq!(format_component_field(&ty, None, Some(&valid_default)), valid_id);
}
