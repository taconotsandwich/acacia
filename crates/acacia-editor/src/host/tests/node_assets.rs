use super::*;

#[test]
fn host_route_edits_node_asset_node_field() {
    let (mut host, asset_path, temp) = host_with_saved_node_asset();
    let asset_id = host
        .service()
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == asset_path)
        .unwrap()
        .id
        .clone();
    let project_dir = temp.path().join("sample-project");
    let node_path = project_dir.join(&asset_path);
    let node_toml = acacia_node::read_node_file(&node_path).unwrap();
    let node_file: acacia_node::NodeFile = toml::from_str(&node_toml).unwrap();
    let node_id = node_file.nodes[0].id.to_string();

    let response = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Assets.NodeAssets.SetNodeField")
            .with_argument("asset", asset_id.into())
            .with_argument("node", node_id.into())
            .with_argument("field", "name".into())
            .with_argument("value", "Card QA".into()),
    );

    assert!(response.is_success(), "edit node asset field: {response:?}");
    let node_toml = acacia_node::read_node_file(&node_path).unwrap();
    let node_file: acacia_node::NodeFile = toml::from_str(&node_toml).unwrap();
    assert_eq!(node_file.nodes[0].name, "Card QA");
}

/// Regression (live-found): Instantiate is deterministic too. An absent
/// `parent` lands the new instance at the top level of the open node file,
/// independent of the current selection.
#[test]
fn host_instantiate_absent_parent_ignores_selection_and_lands_top_level() {
    let (mut host, asset_path, _temp) = host_with_saved_node_asset();
    // Select an existing node; instantiate must still land at top level.
    let selected = host.service().snapshot().nodes[0].id.clone();
    host.service_mut().select_node(&selected);

    let response = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.World.NodeAssets.Instantiate")
            .with_argument("nodeAssetPath", asset_path.into()),
    );

    assert!(
        response.is_success(),
        "absent-parent instantiate: {response:?}"
    );
    let node_id = response.value.unwrap().as_str().unwrap().to_string();
    let node = host
        .service()
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .expect("instance is in the snapshot");
    assert!(
        node.parent_id.is_none(),
        "absent parent must land at top level regardless of selection, got {:?}",
        node.parent_id
    );
}

/// Same determinism guarantee for Instantiate with an explicit JSON `null`
/// parent.
#[test]
fn host_instantiate_null_parent_ignores_selection_and_lands_top_level() {
    let (mut host, asset_path, _temp) = host_with_saved_node_asset();
    let selected = host.service().snapshot().nodes[0].id.clone();
    host.service_mut().select_node(&selected);

    let response = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.World.NodeAssets.Instantiate")
            .with_argument("nodeAssetPath", asset_path.into())
            .with_argument("parent", EditorHostValue::Null),
    );

    assert!(
        response.is_success(),
        "null-parent instantiate: {response:?}"
    );
    let node_id = response.value.unwrap().as_str().unwrap().to_string();
    let node = host
        .service()
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .expect("instance is in the snapshot");
    assert!(
        node.parent_id.is_none(),
        "null parent must land at top level regardless of selection, got {:?}",
        node.parent_id
    );
}

#[test]
fn host_routes_component_field_edit_by_entity_id() {
    let (mut host, node_id) = audio_listener_host();

    let response = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.World.WorldInspector.SetComponentField")
            .with_argument("node", node_id.clone().into())
            .with_argument("component", "AudioListener".into())
            .with_argument("field", "volume".into())
            .with_argument("value", "0.5".into()),
    );

    assert!(response.is_success());
    let volume = host
        .service()
        .snapshot()
        .inspector_fields
        .into_iter()
        .find(|field| field.group == "Audio Listener" && field.name == "Volume")
        .unwrap()
        .value;
    assert_eq!(volume, "0.500");
}

#[test]
fn host_component_field_edit_requires_value_argument() {
    let (mut host, node_id) = audio_listener_host();

    let response = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.World.WorldInspector.SetComponentField")
            .with_argument("node", node_id.into())
            .with_argument("component", "AudioListener".into())
            .with_argument("field", "volume".into()),
    );

    assert_eq!(
        response.error.unwrap().kind,
        EditorHostErrorKind::InvalidArguments
    );
}

#[test]
fn host_routes_typed_inspector_schema_values_and_component_lifecycle() {
    let (mut host, node_id) = audio_listener_host();
    let listener_ref = object([
        ("stableId", "acacia.audio.AudioListener".into()),
        ("displayName", "Audio Listener".into()),
    ]);
    let emitter_ref = object([
        ("stableId", "acacia.audio.AudioEmitter".into()),
        ("displayName", "Audio Emitter".into()),
    ]);

    let schemas = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.GetComponentSchemas")
            .with_argument("node", node_id.clone().into()),
    );
    assert!(schemas.is_success());
    let EditorHostValue::List(schemas) = schemas.value.unwrap() else {
        panic!("expected schema list");
    };
    assert_eq!(schemas.len(), 1);
    assert_eq!(string_field(&schemas[0], "displayName"), "Audio Listener");
    let properties = list_field(&schemas[0], "properties");
    assert_eq!(string_field(&properties[0], "kind"), "Float");
    assert_eq!(string_field(&properties[1], "kind"), "Node");
    assert_eq!(
        string_field(&properties[1], "typeName"),
        "acacia.audio.AudioEmitter"
    );

    let value = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.GetValue")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", listener_ref.clone())
            .with_argument("path", "volume".into()),
    );
    assert!(value.is_success());
    assert_eq!(
        string_field(value.value.as_ref().unwrap(), "kind"),
        "Double"
    );
    assert_eq!(f64_field(value.value.as_ref().unwrap(), "doubleValue"), 1.0);

    let target_value = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.GetValue")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", listener_ref.clone())
            .with_argument("path", "targetEmitter".into()),
    );
    assert!(target_value.is_success());
    let target_value = target_value.value.as_ref().unwrap();
    assert_eq!(string_field(target_value, "kind"), "Node");
    assert_eq!(string_field(target_value, "nodeValue"), node_id);
    assert_eq!(
        string_field(target_value, "typeName"),
        "acacia.audio.AudioEmitter"
    );

    let clear_target = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.SetValue")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", listener_ref)
            .with_argument("path", "targetEmitter".into())
            .with_argument(
                "value",
                object([
                    ("kind", "Node".into()),
                    ("nodeValue", String::new().into()),
                    ("typeName", "ignored.by.edit.transport".into()),
                ]),
            ),
    );
    assert!(clear_target.is_success());

    let attachable = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.GetAttachableComponents")
            .with_argument("node", node_id.clone().into()),
    );
    assert!(attachable.is_success());
    let EditorHostValue::List(attachable) = attachable.value.unwrap() else {
        panic!("expected attachable list");
    };
    assert!(attachable
        .iter()
        .any(|schema| string_field(schema, "displayName") == "Audio Emitter"));

    let attached = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.AttachComponent")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", emitter_ref.clone()),
    );
    assert!(attached.is_success());

    let edited = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.SetValue")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", emitter_ref.clone())
            .with_argument("path", "gain".into())
            .with_argument(
                "value",
                object([
                    ("kind", "Double".into()),
                    ("doubleValue", EditorHostValue::F64(0.5)),
                ]),
            ),
    );
    assert!(edited.is_success());
    let edited_value = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.GetValue")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", emitter_ref.clone())
            .with_argument("path", "gain".into()),
    );
    assert_eq!(
        f64_field(edited_value.value.as_ref().unwrap(), "doubleValue"),
        0.5
    );

    let reset = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.ResetComponent")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", emitter_ref.clone()),
    );
    assert!(reset.is_success());
    let reset_value = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.GetValue")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", emitter_ref.clone())
            .with_argument("path", "gain".into()),
    );
    assert_eq!(
        f64_field(reset_value.value.as_ref().unwrap(), "doubleValue"),
        0.75
    );

    let context = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.Inspect")
            .with_argument("node", node_id.clone().into()),
    );
    assert!(context.is_success());
    assert_eq!(
        list_field(context.value.as_ref().unwrap(), "nodes").len(),
        1
    );
    assert_eq!(
        list_field(context.value.as_ref().unwrap(), "components").len(),
        2
    );

    let removed = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.RemoveComponent")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", emitter_ref),
    );
    assert!(removed.is_success());
    let schemas = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.GetComponentSchemas")
            .with_argument("node", node_id.into()),
    );
    let EditorHostValue::List(schemas) = schemas.value.unwrap() else {
        panic!("expected schema list");
    };
    assert!(!schemas
        .iter()
        .any(|schema| string_field(schema, "displayName") == "Audio Emitter"));
}
