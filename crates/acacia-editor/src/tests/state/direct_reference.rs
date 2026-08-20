use super::*;

#[test]
fn nested_dynamic_reference_collection_uses_its_exact_authoritative_path() {
    let (mut state, node_id, enemy_id) = nested_reference_collection_state();
    state.select_node(&node_id);
    state
        .mutate_node_component_array(
            &node_id,
            "NestedOwner",
            "settings.targets",
            ComponentArrayOp::Insert,
        )
        .unwrap();
    state
        .set_node_component_reference_type(
            &node_id,
            "NestedOwner",
            "settings.targets[1]",
            Some(enemy_id),
        )
        .unwrap();
    state
        .mutate_node_component_array(
            &node_id,
            "NestedOwner",
            "settings.targets",
            ComponentArrayOp::Remove(0),
        )
        .unwrap();
    assert_eq!(
        state.nodes[0].components["NestedOwner"]["settings"]["targets"][0].as_integer(),
        Some(1)
    );
    assert_eq!(state.nodes[0].refs.get(1).unwrap().type_id(), enemy_id);
    let row = state
        .snapshot()
        .inspector_fields
        .into_iter()
        .find(|field| field.field_key == "settings.targets[0]")
        .unwrap();
    assert_eq!(row.editor_kind, "reference-type");
    let header = state
        .snapshot()
        .inspector_fields
        .into_iter()
        .find(|field| field.field_key == "settings.targets")
        .unwrap();
    assert_eq!(header.editor_kind, "array-header");
    assert_eq!(header.value, "1");
}
