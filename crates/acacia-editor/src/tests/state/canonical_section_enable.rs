use super::*;

#[test]
fn canonical_component_and_transform_enable_overrides_round_trip_and_revert() {
    let path = "crate.glb#node.acacia";
    let root_id = Uuid::new_v4().to_string();
    let mut state = EditorState::default();
    state.set_component_manifest(render3d_component_manifest());
    state
        .node_asset_sources
        .insert(path.into(), imported_fragment_node_file());
    attach_world_document(&mut state);
    state.set_nodes(vec![imported_fragment_instance(&root_id, path)]);
    let member = state
        .expanded_nodes()
        .iter()
        .find(|n| n.name == "Knob")
        .unwrap()
        .id
        .clone();
    state.select_node(&member);
    for section in ["MeshRenderer3D", "Transform3D"] {
        state
            .set_section_enabled_on_node(&member, section, false)
            .unwrap();
        assert!(
            !state
                .snapshot()
                .inspector_sections
                .iter()
                .find(|s| s.fold_key == section)
                .unwrap()
                .enabled
        );
    }
    let file = state.to_node_file().unwrap();
    let source = toml::to_string(&file).unwrap();
    assert!(source.contains("__acacia"));
    state.undo();
    assert!(
        state
            .snapshot()
            .inspector_sections
            .iter()
            .find(|s| s.fold_key == "Transform3D")
            .unwrap()
            .enabled
    );
    state
        .set_section_enabled_on_node(&member, "MeshRenderer3D", true)
        .unwrap();
    assert!(state.nodes[0].overrides.is_none());
}

#[test]
fn section_overrides_enable_disabled_source_and_revert_to_disabled() {
    let path = "disabled.glb#node.acacia";
    let root_id = Uuid::new_v4().to_string();
    let mut source = imported_fragment_node_file();
    let knob = source
        .nodes
        .iter_mut()
        .find(|node| &*node.name == "Knob")
        .unwrap();
    let key = DescriptorKey::new("acacia.render3d.MeshRenderer3D")
        .unwrap()
        .descriptor_id()
        .to_string();
    acacia_node::set_component_table_enabled(
        knob.components
            .get_mut(&key)
            .unwrap()
            .as_table_mut()
            .unwrap(),
        false,
    );
    knob.transform_3d.as_mut().unwrap().metadata.enabled = false;
    let mut state = EditorState::default();
    state.set_component_manifest(render3d_component_manifest());
    state.node_asset_sources.insert(path.into(), source);
    attach_world_document(&mut state);
    state.set_nodes(vec![imported_fragment_instance(&root_id, path)]);
    let member = state
        .expanded_nodes()
        .iter()
        .find(|node| &*node.name == "Knob")
        .unwrap()
        .id
        .clone();
    state.select_node(&member);
    for section in ["MeshRenderer3D", "Transform3D"] {
        assert!(
            !state
                .snapshot()
                .inspector_sections
                .iter()
                .find(|s| s.fold_key == section)
                .unwrap()
                .enabled
        );
        state
            .set_section_enabled_on_node(&member, section, true)
            .unwrap();
        let snapshot = state.snapshot();
        let changed = snapshot
            .inspector_sections
            .iter()
            .find(|s| s.fold_key == section)
            .unwrap();
        assert!(changed.enabled);
        assert!(changed.is_modified);
    }
    let saved = state.to_node_file().unwrap();
    assert!(toml::to_string(&saved).unwrap().contains("enabled = true"));
    for section in ["MeshRenderer3D", "Transform3D"] {
        state
            .set_section_enabled_on_node(&member, section, false)
            .unwrap();
        assert!(
            !state
                .snapshot()
                .inspector_sections
                .iter()
                .find(|s| s.fold_key == section)
                .unwrap()
                .enabled
        );
    }
    assert!(state.nodes[0].overrides.is_none());
}
