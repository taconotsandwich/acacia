use acacia_core::engine::EntityBits;
use std::{cell::RefCell, collections::BTreeSet, path::Path, rc::Rc};

use acacia_animation3d::{BoneTransform, Skeleton3D};
use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportPrimaryInput, ImportRecord, ImportTarget, ImporterActionIdentity,
    ImporterImplementation, ImporterSettings, ManifestOutput, ProjectImportStore, hash_bytes,
};
use acacia_core::{Asset, AssetId};
use acacia_editor::{
    host::EditorHost,
    session::EditorSession,
    state::{EditorState, Node, NodeDimension},
};
use acacia_editor_protocol::{EditorHostError, EditorHostErrorKind, EditorHostRequest, EditorHostValue};
use acacia_editor_rs::{
    CodeLoadReason, CodeUnloadReason, LinkedEditorSession, LinkedEditors,
    native::{EditorDomOp, HostRequest, PresentationOperation, PresentationUIEvent},
};
use acacia_node::NodeComponentRegistry;
use acacia_ui_api::{
    UIActionModifiers, UIActionPayload, UIActionPayloadData, UIBindingId, UICollectionId, UICollectionKey,
    UIDispatchPhase, UIEventId, UIEventKey, UIEventPhase, UIPointerButton, UIPointerButtons, UIPointerFacts,
    UIPointerId, UIPointerType, UIPropertyId, UIValue,
};
use glam::Mat4;
use serde_json::{Value, json};
use tempfile::TempDir;

use super::model::{COMPONENT_KEY, RagdollInspectorModel, RagdollRowData, SkeletonBoneOption, SkeletonBonesState};

fn sample_skeleton() -> Skeleton3D {
    acacia_animation3d::engine::skeleton_new(
        vec!["Hips".into(), "Spine".into(), "Head".into()],
        vec![-1, 0, 1],
        vec![BoneTransform::IDENTITY; 3],
        vec![Mat4::IDENTITY; 3],
    )
}

fn publish_skeleton(project: &Path, skeleton: &Skeleton3D) -> AssetId {
    let bytes = acacia_animation3d::asset_codec::encode(skeleton).expect("encode skeleton");
    let target = ImportTarget::editor();
    let path = "assets/hero.skeleton.acaciadata";
    let mut write = ProjectImportStore::begin_write(project).expect("begin import write");
    let id = write
        .registry_mut()
        .register_authored_source(path, Skeleton3D::TYPE_NAME)
        .expect("register skeleton source");
    let savepoint = write.begin_savepoint().expect("begin savepoint");
    let staged = savepoint.output_dir().join(format!("{id}.bin"));
    std::fs::write(&staged, &bytes).expect("write skeleton bytes");
    let prepared = savepoint.prepare(&[staged]).expect("prepare savepoint");
    let digest = prepared
        .outputs()
        .next()
        .expect("staged output")
        .object_sha256()
        .clone();
    let action = ImportActionIdentity::new(
        ImportPrimaryInput::new(id, AssetKey::project(path).expect("asset key"), hash_bytes(&bytes))
            .expect("primary input"),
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
        .expect("importer identity"),
    )
    .expect("import action");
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
        .expect("upsert manifest");
    write.publish_savepoint(prepared).expect("publish savepoint");
    write.commit().expect("commit import store");
    id
}

fn ragdoll_session(with_skeleton: bool) -> (TempDir, EditorHost, EditorSession) {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().expect("tempdir");
    let skeleton_id = with_skeleton.then(|| publish_skeleton(project.path(), &sample_skeleton()));

    let (_, base_session) = acacia_editor_host::project_init::empty_editor().expect("empty editor");
    let mut manifest = base_session
        .editor_state()
        .component_manifest()
        .cloned()
        .expect("builtin manifest");
    let mut registry = NodeComponentRegistry::new();
    acacia_animation3d::node_descriptors::register_animation_node_descriptors(&mut registry);
    for entry in registry.descriptors() {
        if !manifest
            .components
            .iter()
            .any(|existing| existing.key == entry.component_descriptor.key)
        {
            manifest.components.push(entry.component_descriptor.clone());
        }
    }

    let mut state = EditorState::default();
    state.set_project("Ragdoll", project.path().display().to_string(), "Loaded");
    state.set_component_manifest(manifest);

    let mut controller = Node::new_with_dimension("hero", "Hero", NodeDimension::D3);
    if let Some(skeleton_id) = skeleton_id {
        let mut skeleton_ref = acacia_binary::Table::new();
        skeleton_ref.insert("Skeleton".into(), acacia_binary::Value::String(skeleton_id.to_string()));
        controller
            .components
            .insert("SkeletonRef".into(), acacia_binary::Value::Table(skeleton_ref));
    }
    let mut ragdoll = acacia_binary::Table::new();
    ragdoll.insert("RecoveryRootBone".into(), acacia_binary::Value::Integer(0));
    ragdoll.insert("Bones".into(), acacia_binary::Value::Array(Vec::new()));
    controller
        .components
        .insert("RagdollMapping3D".into(), acacia_binary::Value::Table(ragdoll));

    let mut pelvis = Node::new_with_dimension("body_pelvis", "Pelvis", NodeDimension::D3);
    pelvis.parent_id = Some("hero".into());
    let mut spine = Node::new_with_dimension("body_spine", "SpineBody", NodeDimension::D3);
    spine.parent_id = Some("hero".into());
    let mut head = Node::new_with_dimension("body_head", "HeadBody", NodeDimension::D3);
    head.parent_id = Some("body_spine".into());

    state.set_nodes(vec![controller, pelvis, spine, head]);
    state.select_node("hero");
    (project, EditorHost::new(), EditorSession::from_state(state))
}

fn dispatch_host(host: &EditorHost, session: &mut EditorSession, api: &str, arguments: Value) -> Result<Value, String> {
    let mut request = EditorHostRequest::new(api);
    if let Some(entries) = arguments.as_object() {
        for (key, value) in entries {
            request = request.with_argument(key, EditorHostValue::from_json(value.clone()));
        }
    }
    let response = host.dispatch(session, request);
    if let Some(error) = response.error {
        return Err(error.message);
    }
    Ok(response
        .value
        .map(|value| serde_json::to_value(value).expect("serialize host value"))
        .unwrap_or(Value::Null))
}

fn wire_event(
    sequence: u64,
    id: &str,
    collection_key: Option<UICollectionKey>,
    key: UIEventKey,
    payload: UIActionPayload,
) -> PresentationUIEvent {
    let target = acacia_core::Entity::new(1, 1);
    let canvas = acacia_core::Entity::new(1, 0);
    let event = acacia_ui_api::engine::event_from_action(acacia_ui_api::engine::UIActionEventInit {
        canvas,
        frame: 1,
        sequence,
        window: acacia_core::engine::window_id_from_raw(1),
        target,
        current_target: target,
        dispatch_phase: UIDispatchPhase::Target,
        key,
        modifiers: UIActionModifiers::NONE,
        authored_id: id.to_owned(),
        collection_view: collection_key.as_ref().map(|_| acacia_core::Entity::new(2, 1)),
        collection_key,
        payload: payload.data(),
    })
    .expect("build ui event");
    PresentationUIEvent {
        frame: 1,
        sequence,
        wire: acacia_ui_api::event_codec::encode_ui_event(&event).expect("encode ui event"),
    }
}

fn click_wire(sequence: u64, id: &str, row: Option<usize>) -> PresentationUIEvent {
    let facts = UIPointerFacts {
        pointer: UIPointerId::new(1),
        pointer_type: UIPointerType::Mouse,
        button: UIPointerButton::Primary,
        buttons: UIPointerButtons::PRIMARY,
        window_x: 0.0,
        window_y: 0.0,
        delta_x: 0.0,
        delta_y: 0.0,
        pressure: 1.0,
        click_count: 1,
    };
    wire_event(
        sequence,
        id,
        row.map(|index| UICollectionKey::Integer(index as i64)),
        UIEventId::Click.at(UIEventPhase::End),
        UIActionPayload::new(UIActionPayloadData::Pointer(facts)),
    )
}

fn select_change_wire(sequence: u64, id: &str, index: i64) -> PresentationUIEvent {
    wire_event(
        sequence,
        id,
        None,
        UIEventKey::change(UIPropertyId::SELECTED_INDEX),
        UIActionPayload::new(UIActionPayloadData::Value(UIValue::Integer(index))),
    )
}

fn text_change_wire(sequence: u64, id: &str, text: &str) -> PresentationUIEvent {
    wire_event(
        sequence,
        id,
        None,
        UIEventKey::change(UIPropertyId::TEXT),
        UIActionPayload::new(UIActionPayloadData::Value(UIValue::Text(text.into()))),
    )
}

#[test]
fn embedded_ragdoll_mapping_document_decodes_as_a_compiled_ui_node_file() {
    let plugins = BTreeSet::from(["acacia_animation3d_editor".to_owned()]);
    let linked = LinkedEditorSession::default();
    let bytes = linked
        .package_asset(&plugins, "package://acacia-animation3d/ragdoll-mapping.html")
        .expect("ragdoll-mapping.html must be embedded");
    let decoded = acacia_node::binary::read::read_binary(bytes).expect("decode compiled ragdoll-mapping.html");
    assert!(!decoded.nodes.is_empty());
}

#[test]
fn model_reads_bones_by_name_adds_rows_at_weight_one_and_edits_rows() {
    let (_project, host, mut session) = ragdoll_session(true);
    let mut model = RagdollInspectorModel::empty("hero");
    model
        .refresh(&mut |api, args| dispatch_host(&host, &mut session, api, args))
        .expect("initial refresh");

    assert!(model.has_skeleton());
    assert_eq!(
        model.snapshot.skeleton,
        SkeletonBonesState::Available(vec![
            SkeletonBoneOption {
                index: 0,
                name: "Hips".into(),
                parent: None,
            },
            SkeletonBoneOption {
                index: 1,
                name: "Spine".into(),
                parent: Some(0),
            },
            SkeletonBoneOption {
                index: 2,
                name: "Head".into(),
                parent: Some(1),
            },
        ])
    );
    assert_eq!(model.bone_label(1), "#1 Spine");
    assert!(model.snapshot.rows.is_empty());
    assert_eq!(model.selected_row, None);

    model
        .add_row(&mut |api, args| dispatch_host(&host, &mut session, api, args))
        .expect("add row 0");
    assert_eq!(model.snapshot.rows.len(), 1);
    assert_eq!(model.selected_row, Some(0));
    assert_eq!(
        model.snapshot.rows[0],
        RagdollRowData {
            bone_index: 0,
            body: String::new(),
            physics_weight: 1.0,
        }
    );

    model
        .set_row_body(0, "body_pelvis", &mut |api, args| {
            dispatch_host(&host, &mut session, api, args)
        })
        .expect("set row 0 body");
    model
        .add_row(&mut |api, args| dispatch_host(&host, &mut session, api, args))
        .expect("add row 1");
    assert_eq!(model.selected_row, Some(1));
    assert_eq!(model.snapshot.rows[1].physics_weight, 1.0);

    model
        .set_selected_bone_from_option(1, &mut |api, args| dispatch_host(&host, &mut session, api, args))
        .expect("pick Spine by option index");
    model
        .set_row_body(1, "body_spine", &mut |api, args| {
            dispatch_host(&host, &mut session, api, args)
        })
        .expect("set row 1 body");
    model
        .set_selected_weight_text("0.65", &mut |api, args| dispatch_host(&host, &mut session, api, args))
        .expect("set row 1 weight");
    model
        .set_recovery_root_from_option(1, &mut |api, args| dispatch_host(&host, &mut session, api, args))
        .expect("set recovery root to Spine");

    assert_eq!(model.snapshot.recovery_root_bone, 1);
    assert_eq!(model.snapshot.rows[1].bone_index, 1);
    assert_eq!(model.snapshot.rows[1].body, "body_spine");
    assert!((model.snapshot.rows[1].physics_weight - 0.65).abs() < 1e-5);
    assert_eq!(model.status_message(), None);

    model
        .set_selected_weight_text("1.5", &mut |api, args| dispatch_host(&host, &mut session, api, args))
        .expect("invalid weight handled");
    assert!(
        model
            .status_message()
            .as_deref()
            .is_some_and(|message| message.contains("between 0 and 1"))
    );
    assert!((model.snapshot.rows[1].physics_weight - 0.65).abs() < 1e-5);

    model
        .move_row(1, -1, &mut |api, args| dispatch_host(&host, &mut session, api, args))
        .expect("move Spine row up");
    assert_eq!(model.selected_row, Some(0));
    assert_eq!(model.snapshot.rows[0].bone_index, 1);
    assert_eq!(model.snapshot.rows[1].bone_index, 0);

    model
        .remove_row(1, &mut |api, args| dispatch_host(&host, &mut session, api, args))
        .expect("remove Hips row");
    assert_eq!(model.snapshot.rows.len(), 1);
    assert_eq!(model.snapshot.rows[0].bone_index, 1);

    assert!(session.undo().is_success());
    model
        .refresh(&mut |api, args| dispatch_host(&host, &mut session, api, args))
        .expect("refresh after undo");
    assert_eq!(model.snapshot.rows.len(), 2);
}

#[test]
fn model_falls_back_cleanly_without_skeleton_and_reports_diagnostics() {
    let (_project, host, mut session) = ragdoll_session(false);
    let mut model = RagdollInspectorModel::empty("hero");
    model
        .refresh(&mut |api, args| dispatch_host(&host, &mut session, api, args))
        .expect("refresh without skeleton");
    assert!(!model.has_skeleton());
    assert!(
        model
            .status_message()
            .as_deref()
            .is_some_and(|status| status.contains("SkeletonRef"))
    );

    model
        .add_row(&mut |api, args| dispatch_host(&host, &mut session, api, args))
        .expect("add row without skeleton");
    model
        .set_selected_bone_text("4", &mut |api, args| dispatch_host(&host, &mut session, api, args))
        .expect("set numeric bone");
    model
        .set_recovery_root_text("4", &mut |api, args| dispatch_host(&host, &mut session, api, args))
        .expect("set numeric recovery root");
    assert_eq!(model.snapshot.rows[0].bone_index, 4);
    assert_eq!(model.snapshot.recovery_root_bone, 4);
    assert_eq!(model.bone_label(4), "#4");
    assert!(
        model
            .status_message()
            .as_deref()
            .is_some_and(|status| status.contains("assign a rigid body"))
    );
}

#[test]
fn component_editor_session_mounts_handles_ui_actions_and_unsubscribes_on_disable() {
    let (project, host, editor_session) = ragdoll_session(true);
    let editor_session = Rc::new(RefCell::new(editor_session));
    let pending = Rc::new(RefCell::new(Vec::<PresentationUIEvent>::new()));
    let dom_ops = Rc::new(RefCell::new(Vec::<EditorDomOp>::new()));

    let session_ref = editor_session.clone();
    let pending_ref = pending.clone();
    let dom_ops_ref = dom_ops.clone();
    let plugins = BTreeSet::from(["acacia_animation3d_editor".to_owned()]);
    let linked = LinkedEditorSession::default();
    let init_failures = linked
        .initialize(
            &plugins,
            Some(project.path()),
            &json!({ "windows": [] }),
            CodeLoadReason::Initial,
            Box::new(move |request| match request {
                HostRequest::ClaimToken => Ok(json!(10)),
                HostRequest::Editor { api, arguments } => {
                    dispatch_host(&host, &mut session_ref.borrow_mut(), &api, arguments).map_err(|message| {
                        EditorHostError {
                            kind: EditorHostErrorKind::HostFailure,
                            message,
                        }
                    })
                }
                HostRequest::Presentation { operation, .. } => match operation {
                    PresentationOperation::TakeEvents => Ok(json!(std::mem::take(&mut *pending_ref.borrow_mut()))),
                    PresentationOperation::DocumentInstance => Ok(json!(1_u64)),
                    PresentationOperation::Apply { op } => {
                        dom_ops_ref.borrow_mut().push(op);
                        Ok(json!({ "Ok": null }))
                    }
                    _ => Ok(Value::Null),
                },
            }),
        )
        .expect("initialize linked editor session");
    assert_eq!(init_failures, json!([]));

    let section = json!({
        "id": format!("hero:{COMPONENT_KEY}"),
        "node": "hero",
        "nodes": ["hero"],
        "componentType": COMPONENT_KEY,
    });
    let shown = linked.call("inspectorShow", &json!([section])).expect("show inspector");
    assert_eq!(
        shown[0]["document"],
        "package://acacia-animation3d/ragdoll-mapping.html"
    );
    assert!(shown[0]["defaultFields"].is_null());
    assert_ne!(linked.subscribed_events(), 0);
    assert!(
        linked
            .package_asset(&plugins, "package://acacia-animation3d/ragdoll-mapping.html")
            .is_ok()
    );

    linked
        .call("inspectorPresent", &json!({ format!("hero:{COMPONENT_KEY}"): 1 }))
        .expect("mount present");
    assert_eq!(linked.call("inspectorFailures", &Value::Null).unwrap(), json!([]));
    assert!(
        dom_ops.borrow().iter().any(|op| matches!(
            op,
            EditorDomOp::ReplaceCollection { collection, records, .. }
                if *collection == UICollectionId::from_name("ragdoll-recovery-options") && records.len() == 3
        )),
        "mount populates skeleton bone options in recovery dropdown"
    );

    dom_ops.borrow_mut().clear();
    pending.borrow_mut().extend([
        click_wire(1, "ragdoll-add-row", None),
        select_change_wire(2, "ragdoll-row-bone", 1),
        select_change_wire(3, "ragdoll-row-body", 1),
        text_change_wire(4, "ragdoll-row-weight", "0.75"),
        select_change_wire(5, "ragdoll-recovery-root", 1),
    ]);
    linked
        .call("inspectorPresent", &json!({ format!("hero:{COMPONENT_KEY}"): 1 }))
        .expect("action present");
    assert_eq!(linked.call("inspectorFailures", &Value::Null).unwrap(), json!([]));

    let verify_host = EditorHost::new();
    let mut verify_session = editor_session.borrow_mut();
    let mut check = RagdollInspectorModel::empty("hero");
    check
        .refresh(&mut |api, args| dispatch_host(&verify_host, &mut verify_session, api, args))
        .expect("verify state");
    assert_eq!(check.snapshot.recovery_root_bone, 1);
    assert_eq!(check.snapshot.rows.len(), 1);
    assert_eq!(check.snapshot.rows[0].bone_index, 1);
    assert_eq!(check.snapshot.rows[0].body, "body_pelvis");
    assert!((check.snapshot.rows[0].physics_weight - 0.75).abs() < 1e-5);
    drop(verify_session);

    // Add a second row (default weight 1.0), select row 0, move it down, move it back up, and remove row 1.
    pending.borrow_mut().extend([
        click_wire(6, "ragdoll-add-row", None),
        select_change_wire(7, "ragdoll-row-bone", 2),
        click_wire(8, "ragdoll-row-select", Some(0)),
        click_wire(9, "ragdoll-row-down", Some(0)),
        click_wire(10, "ragdoll-row-up", Some(1)),
        click_wire(11, "ragdoll-row-remove", Some(1)),
    ]);
    linked
        .call("inspectorPresent", &json!({ format!("hero:{COMPONENT_KEY}"): 1 }))
        .expect("row gestures present");
    assert_eq!(linked.call("inspectorFailures", &Value::Null).unwrap(), json!([]));

    let mut verify_session = editor_session.borrow_mut();
    check
        .refresh(&mut |api, args| dispatch_host(&verify_host, &mut verify_session, api, args))
        .expect("verify after row gestures");
    assert_eq!(check.snapshot.rows.len(), 1);
    assert_eq!(check.snapshot.rows[0].bone_index, 1);

    // Undo restores the removed second row (at weight 1.0) and UndoChanged repaints.
    assert!(verify_session.undo().is_success());
    drop(verify_session);
    dom_ops.borrow_mut().clear();
    let event_failures = linked
        .call("event", &json!({ "kind": "undoChanged" }))
        .expect("deliver undo event");
    assert_eq!(event_failures, json!([]));
    assert!(
        dom_ops.borrow().iter().any(|op| matches!(
            op,
            EditorDomOp::ApplyBindings { writes, .. }
                if writes.iter().any(|write| {
                    write.binding == UIBindingId::from_name("ragdoll-row-count")
                        && write.value == UIValue::Text("Bones (2)".into())
                })
        )),
        "UndoChanged refreshes the mounted inspector bindings"
    );

    linked.call("inspectorShow", &json!([])).expect("hide inspector");
    assert_eq!(linked.subscribed_events(), 0);
    assert_eq!(linked.shutdown(CodeUnloadReason::Shutdown), json!([]));
}

#[test]
fn diagnostics_flag_duplicates_out_of_range_bones_controller_body_and_zero_weight_root() {
    let (_project, host, session) = ragdoll_session(true);
    let mut state = session.editor_state().clone();
    let mut left_arm = Node::new_with_dimension("left_arm", "Arm", NodeDimension::D3);
    left_arm.parent_id = Some("body_pelvis".into());
    let mut right_arm = Node::new_with_dimension("right_arm", "Arm", NodeDimension::D3);
    right_arm.parent_id = Some("body_spine".into());
    let mut nodes: Vec<Node> = state.snapshot().nodes.iter().map(|node| (**node).clone()).collect();
    nodes.push(left_arm);
    nodes.push(right_arm);
    state.set_nodes(nodes);
    let mut session = EditorSession::from_state(state);

    let mut model = RagdollInspectorModel::empty("hero");
    model
        .refresh(&mut |api, args| dispatch_host(&host, &mut session, api, args))
        .expect("refresh");
    let body_options = model.body_options("");
    assert!(body_options.iter().any(|opt| opt.label == "Hero / Pelvis / Arm"));
    assert!(body_options.iter().any(|opt| opt.label == "Hero / SpineBody / Arm"));

    // Two rows on bone #0, first with weight 0 and controller as body, second with out-of-range bone #9.
    model
        .add_row(&mut |api, args| dispatch_host(&host, &mut session, api, args))
        .expect("add row 0");
    model
        .set_row_body(0, "hero", &mut |api, args| {
            dispatch_host(&host, &mut session, api, args)
        })
        .expect("set controller as body");
    model
        .set_row_weight(0, 0.0, &mut |api, args| dispatch_host(&host, &mut session, api, args))
        .expect("set weight 0");
    model
        .add_row(&mut |api, args| dispatch_host(&host, &mut session, api, args))
        .expect("add row 1");
    model
        .set_row_body(1, "body_pelvis", &mut |api, args| {
            dispatch_host(&host, &mut session, api, args)
        })
        .expect("set row 1 body");
    model
        .add_row(&mut |api, args| dispatch_host(&host, &mut session, api, args))
        .expect("add row 2");
    model
        .set_row_bone(2, 9, &mut |api, args| dispatch_host(&host, &mut session, api, args))
        .expect("set out of range bone");
    model
        .set_row_body(2, "body_pelvis", &mut |api, args| {
            dispatch_host(&host, &mut session, api, args)
        })
        .expect("set duplicate body");
    model
        .set_recovery_root_bone(2, &mut |api, args| dispatch_host(&host, &mut session, api, args))
        .expect("set unmapped recovery root");

    let status = model.status_message().expect("expected diagnostics");
    assert!(status.contains("body cannot be the controller node"), "{status}");
    assert!(status.contains("outside the skeleton"), "{status}");
    assert!(status.contains("mapped more than once"), "{status}");
    assert!(status.contains("weight > 0"), "{status}");
}
