use super::*;

#[test]
fn section_enable_accepts_every_set_value_component_key() {
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.Marker").unwrap(),
        "Marker",
        "Test Marker",
        ComponentCategory::Rendering,
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    descriptor.enableable = true;
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "weight",
        "Weight",
        FieldType::F32
    ));
    let keys = [
        descriptor.name.clone(),
        descriptor.key.to_string(),
        descriptor.id.to_string(),
        descriptor.display_name.clone(),
    ];
    for key in keys {
        let mut manifest = DescriptorManifest::new();
        manifest.components.push(descriptor.clone());
        let mut state = EditorState::default();
        state.set_component_manifest(manifest);
        let mut node = Node::new(uuid::Uuid::new_v4().to_string(), "Actor");
        let id = node.id.clone();
        node.components.insert(
            "Marker".into(),
            acacia_binary::Value::Table(acacia_binary::Table::new()),
        );
        state.set_nodes(vec![node]);
        let mut host = EditorFixture::with_session(EditorSession::from_state(state));
        let value = host.dispatch(
            EditorHostRequest::new("Acacia.Editor.Inspection.Inspector.SetValue")
                .with_argument("node", id.clone().into())
                .with_argument("componentType", key.clone().into())
                .with_argument("path", "weight".into())
                .with_argument(
                    "value",
                    object([
                        ("kind", "Double".into()),
                        ("doubleValue", EditorHostValue::F64(2.0)),
                    ]),
                ),
        );
        assert!(value.is_success(), "SetValue {key}: {value:?}");
        for enabled in [false, true] {
            let response = host.dispatch(
                EditorHostRequest::new("Acacia.Editor.Inspection.Inspector.SetSectionEnabled")
                    .with_argument("node", id.clone().into())
                    .with_argument("section", key.clone().into())
                    .with_argument("enabled", enabled.into()),
            );
            assert!(
                response.is_success(),
                "SetSectionEnabled {key}: {response:?}"
            );
            let snapshot = host.session.snapshot();
            assert_eq!(
                acacia_node::component_table_enabled(
                    snapshot.nodes[0].components["Marker"].as_table().unwrap()
                ),
                enabled,
            );
            assert!(snapshot.nodes[0].components.contains_key("Marker"));
            host.session.undo();
            assert_eq!(
                acacia_node::component_table_enabled(
                    host.session.snapshot().nodes[0].components["Marker"]
                        .as_table()
                        .unwrap()
                ),
                !enabled,
            );
            host.session.redo();
        }
    }
}
