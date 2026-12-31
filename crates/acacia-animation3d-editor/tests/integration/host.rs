use acacia_animation3d::{BoneTransform, Skeleton3D};
use acacia_animation3d_editor::routes::api;
use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportPrimaryInput, ImportRecord, ImportTarget, ImporterActionIdentity,
    ImporterImplementation, ImporterSettings, ManifestOutput, ProjectImportStore, hash_bytes,
};
use acacia_core::{Asset, AssetId};
use acacia_editor::{
    host::EditorHost,
    session::EditorSession,
    state::{EditorState, Node},
};
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, routes::route_spec};
use glam::Mat4;

fn publish_skeleton(project: &std::path::Path, bytes: &[u8]) -> AssetId {
    let target = ImportTarget::editor();
    let path = "assets/hero.skeleton.acaciadata";
    let mut write = ProjectImportStore::begin_write(project).unwrap();
    let id = write
        .registry_mut()
        .register_authored_source(path, Skeleton3D::TYPE_NAME)
        .unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let staged = savepoint.output_dir().join(format!("{id}.bin"));
    std::fs::write(&staged, bytes).unwrap();
    let prepared = savepoint.prepare(&[staged]).unwrap();
    let digest = prepared.outputs().next().unwrap().object_sha256().clone();
    let action = ImportActionIdentity::new(
        ImportPrimaryInput::new(id, AssetKey::project(path).unwrap(), hash_bytes(bytes)).unwrap(),
        vec![],
        vec![],
        ImporterSettings::empty(),
        target.clone(),
        ImporterActionIdentity::new(
            "test",
            "1",
            "default",
            "acacia-editor",
            "test-engine",
            ImporterImplementation::BuiltIn,
        )
        .unwrap(),
    )
    .unwrap();
    write
        .manifest_mut(&target)
        .upsert(ImportRecord {
            action,
            outputs: vec![ManifestOutput {
                asset_id: id,
                subasset: None,
                type_name: Skeleton3D::TYPE_NAME.into(),
                object_sha256: digest,
                dependencies: vec![],
                references: Vec::new(),
            }],
        })
        .unwrap();
    write.publish_savepoint(prepared).unwrap();
    write.commit().unwrap();
    id
}

fn node_with_skeleton(id: &str, skeleton_value: Option<&str>) -> Node {
    let mut node = Node::new(id, "Hero");
    if let Some(skeleton) = skeleton_value {
        let mut table = acacia_binary::Table::new();
        table.insert(
            "Skeleton".to_string(),
            acacia_binary::Value::String(skeleton.to_string()),
        );
        node.components
            .insert("SkeletonRef".to_string(), acacia_binary::Value::Table(table));
    }
    node
}

#[cfg(feature = "graph")]
#[test]
fn the_linked_handler_reads_an_empty_session_and_refuses_preview_without_a_graph() {
    crate::initialize_editor_registry();
    let host = EditorHost::new();
    let mut session = EditorSession::new();
    let reading = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_ANIMATION_INSPECT),
    );
    assert!(reading.is_success(), "{reading:?}");
    assert_eq!(
        serde_json::to_value(reading.value.unwrap()).unwrap(),
        serde_json::json!({"status": "none"})
    );
    let preview = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_ANIMATION_OPEN_PREVIEW),
    );
    assert!(preview.is_success(), "{preview:?}");
    let value = serde_json::to_value(preview.value.unwrap()).unwrap();
    assert_eq!(value["status"], "refused");
    assert_eq!(value["reason"], "no_graph_open");
}

#[cfg(feature = "graph")]
#[test]
fn package_routes_keep_registry_argument_validation_before_dispatch() {
    crate::initialize_editor_registry();
    let response = EditorHost::new().dispatch(
        &mut EditorSession::new(),
        EditorHostRequest::new(api::EDITOR_SESSION_ANIMATION_STEP_PREVIEW),
    );
    assert_eq!(response.error.unwrap().kind, EditorHostErrorKind::InvalidArguments);
}

#[cfg(feature = "graph")]
#[test]
fn play_preview_state_refuses_a_channel_or_state_its_target_cannot_hold() {
    crate::initialize_editor_registry();
    let host = EditorHost::new();
    let mut session = EditorSession::new();
    let play = |channel: u64, state: u64| {
        EditorHostRequest::new(api::EDITOR_SESSION_ANIMATION_PLAY_PREVIEW_STATE)
            .with_argument("channel", channel.into())
            .with_argument("state", state.into())
    };
    for (request, argument) in [
        (play(u64::from(u32::MAX) + 1, 0), "channel"),
        (play(0, u64::from(u16::MAX) + 1), "state"),
    ] {
        let response = host.dispatch(&mut session, request);
        let error = response
            .error
            .unwrap_or_else(|| panic!("the route took a '{argument}' its target cannot hold"));
        assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments, "{}", error.message);
        assert!(error.message.contains(&format!("'{argument}'")), "{}", error.message);
    }
    // The largest channel and state reach the preview, which is not open.
    let response = host.dispatch(&mut session, play(u64::from(u32::MAX), u64::from(u16::MAX)));
    assert!(response.is_success(), "{response:?}");
    let value = serde_json::to_value(response.value.unwrap()).unwrap();
    assert_eq!(value["status"], "refused");
    assert_eq!(value["reason"], "no_preview");
}

#[test]
fn skeleton_bones_returns_ordered_names_and_parents_on_snapshot_and_session_paths() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    let skeleton = acacia_animation3d::engine::skeleton_new(
        vec!["Hips".into(), "Spine".into(), "Head".into()],
        vec![-1, 0, 1],
        vec![BoneTransform::IDENTITY; 3],
        vec![Mat4::IDENTITY; 3],
    );
    let bytes = acacia_animation3d::asset_codec::encode(&skeleton).unwrap();
    let skeleton_id = publish_skeleton(project.path(), &bytes);

    let mut state = EditorState::default();
    state.set_project("Hero", project.path().to_str().unwrap(), "");
    state.set_nodes(vec![node_with_skeleton("hero", Some(&skeleton_id.to_string()))]);
    let mut session = EditorSession::from_state(state);

    let host = EditorHost::new();
    let request =
        EditorHostRequest::new(api::EDITOR_SESSION_ANIMATION_SKELETON_BONES).with_argument("node", "hero".into());
    let from_query = host.dispatch(&mut session, request.clone());
    assert!(from_query.is_success(), "{from_query:?}");
    let spec = route_spec(api::EDITOR_SESSION_ANIMATION_SKELETON_BONES).unwrap();
    let from_session = host.dispatch_spec_through_session(&mut session, spec, &request);
    assert_eq!(from_query, from_session);

    let value = serde_json::to_value(from_query.value.unwrap()).unwrap();
    assert_eq!(
        value,
        serde_json::json!({
            "status": "ok",
            "skeleton": skeleton_id.to_string(),
            "bones": [
                { "index": 0, "name": "Hips", "parent": null },
                { "index": 1, "name": "Spine", "parent": 0 },
                { "index": 2, "name": "Head", "parent": 1 },
            ],
        })
    );
}

#[test]
fn skeleton_bones_handles_missing_node_missing_ref_unassigned_and_invalid_args() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    let mut state = EditorState::default();
    state.set_project("Hero", project.path().to_str().unwrap(), "");
    state.set_nodes(vec![
        node_with_skeleton("plain", None),
        node_with_skeleton("empty-ref", Some("")),
        node_with_skeleton("nil-ref", Some(&AssetId::NIL.to_string())),
        node_with_skeleton("unimported", Some(&AssetId::new().to_string())),
    ]);
    let mut session = EditorSession::from_state(state);
    let host = EditorHost::new();

    let missing_arg = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_ANIMATION_SKELETON_BONES),
    );
    assert_eq!(missing_arg.error.unwrap().kind, EditorHostErrorKind::InvalidArguments);

    let missing_node = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_ANIMATION_SKELETON_BONES).with_argument("node", "missing".into()),
    );
    assert_eq!(missing_node.error.unwrap().kind, EditorHostErrorKind::State);

    for (node, expected_status, expected_reason) in [
        ("plain", "none", "no_skeleton_ref"),
        ("empty-ref", "none", "unassigned"),
        ("nil-ref", "none", "unassigned"),
        ("unimported", "refused", "missing_import"),
    ] {
        let response = host.dispatch(
            &mut session,
            EditorHostRequest::new(api::EDITOR_SESSION_ANIMATION_SKELETON_BONES).with_argument("node", node.into()),
        );
        assert!(response.is_success(), "{node}: {response:?}");
        let value = serde_json::to_value(response.value.unwrap()).unwrap();
        assert_eq!(value["status"], expected_status, "{node}: {value}");
        assert_eq!(value["reason"], expected_reason, "{node}: {value}");
        assert_eq!(value["bones"], serde_json::json!([]), "{node}: {value}");
    }
}

#[test]
fn skeleton_bones_reports_undecodable_skeleton_import_through_session() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    let skeleton_id = publish_skeleton(project.path(), b"corrupt skeleton bytes");
    let mut state = EditorState::default();
    state.set_project("Hero", project.path().to_str().unwrap(), "");
    state.set_nodes(vec![node_with_skeleton("hero", Some(&skeleton_id.to_string()))]);
    let mut session = EditorSession::from_state(state);

    let host = EditorHost::new();
    let spec = route_spec(api::EDITOR_SESSION_ANIMATION_SKELETON_BONES).unwrap();
    let request =
        EditorHostRequest::new(api::EDITOR_SESSION_ANIMATION_SKELETON_BONES).with_argument("node", "hero".into());
    let response = host.dispatch_spec_through_session(&mut session, spec, &request);
    assert!(response.is_success(), "{response:?}");
    let value = serde_json::to_value(response.value.unwrap()).unwrap();
    assert_eq!(value["status"], "refused");
    assert_eq!(value["reason"], "decode");
    let failed = session.take_failed_loads();
    assert_eq!(failed.len(), 1, "{failed:?}");
    assert_eq!(failed[0].asset_id, skeleton_id);
}
