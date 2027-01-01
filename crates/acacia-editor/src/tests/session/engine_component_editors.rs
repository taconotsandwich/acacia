use acacia_core::{Aabb3D, Vector3};
use std::sync::{Arc, Mutex};

use super::*;
use crate::presentation::asset_structure::AssetStructurePanel;
use crate::presentation::inspector::InspectorPanel;
use crate::session::{ComponentEditorGui, ComponentEditorSection, DefaultFields};

const CAMERA3D_KEY: &str = "acacia.render3d.Camera3D";
const ANGLE_ATTR: &str = "script://GameAssembly/Game.AngleAttribute";

#[derive(Debug, Default)]
struct Camera3DEditor {
    calls: Arc<Mutex<Vec<String>>>,
}

impl ComponentEditorHooks for Camera3DEditor {
    fn run(
        &mut self,
        hook: ComponentEditorHook<'_>,
        target: &ComponentEditorTarget<'_>,
    ) -> Result<ComponentEditorOutcome, ComponentEditorHookError> {
        assert_eq!(target.component_type, CAMERA3D_KEY);
        let near = target
            .values
            .get("near")
            .and_then(acacia_binary::Value::as_float)
            .unwrap();
        let far = target
            .values
            .get("far")
            .and_then(acacia_binary::Value::as_float)
            .unwrap();
        let mut outcome = ComponentEditorOutcome::default();
        let call = match hook {
            ComponentEditorHook::Added => {
                outcome.edits.push(ComponentFieldEdit {
                    path: "near".to_string(),
                    value: crate::session::ComponentFieldEditValue::Text("0.5".to_string()),
                });
                format!("added {near} {far}")
            }
            ComponentEditorHook::Validate { changed } => {
                if far <= near {
                    outcome.refusal = Some(ComponentEditorRefusal {
                        message: "Far clip must exceed Near clip.".to_string(),
                        fixed: false,
                    });
                } else if far > 500.0 {
                    outcome.edits.push(ComponentFieldEdit {
                        path: "far".to_string(),
                        value: crate::session::ComponentFieldEditValue::Text("500".to_string()),
                    });
                    outcome.refusal = Some(ComponentEditorRefusal {
                        message: "Far clip clamped to 500.".to_string(),
                        fixed: true,
                    });
                }
                format!("validate {changed} {near} {far}")
            }
            ComponentEditorHook::Changed { changed } => {
                outcome.edits.push(ComponentFieldEdit {
                    path: "fov".to_string(),
                    value: crate::session::ComponentFieldEditValue::Text((near * 100.0).to_string()),
                });
                outcome.edits.push(ComponentFieldEdit {
                    path: "planes".to_string(),
                    value: crate::session::ComponentFieldEditValue::Json(serde_json::json!([near, far])),
                });
                format!("changed {changed} {near} {far}")
            }
            ComponentEditorHook::FrameBounds => {
                outcome.frame_bounds = (far > 0.0).then(|| {
                    Aabb3D::from_center_half_extents(
                        Vector3::new(0.0, 0.0, 0.0),
                        Vector3::new(1.0, 1.0, far as f32 / 100.0),
                    )
                });
                format!("frame {near} {far}")
            }
        };
        self.calls.lock().unwrap().push(call);
        Ok(outcome)
    }
}

fn camera3d_descriptor() -> acacia_api_desc::ComponentDescriptor {
    let mut camera = acacia_api_desc::component_descriptor!(
        DescriptorKey::new(CAMERA3D_KEY).unwrap(),
        "Camera3D",
        "Camera 3D",
        acacia_api_desc::ComponentCategory::Custom("rendering".to_string()),
        acacia_api_desc::ComponentClassification::authoring(),
        acacia_api_desc::ComponentDimension::Any,
    );
    let mut near = acacia_api_desc::FieldDescriptor::new("near", FieldType::F32).with_display_name("Near");
    near.default_value = Some(acacia_api_desc::DescriptorValue(serde_json::json!(0.1)));
    let mut far = acacia_api_desc::FieldDescriptor::new("far", FieldType::F32).with_display_name("Far");
    far.default_value = Some(acacia_api_desc::DescriptorValue(serde_json::json!(100.0)));
    let mut fov = acacia_api_desc::FieldDescriptor::new("fov", FieldType::F32).with_display_name("Fov");
    fov.default_value = Some(acacia_api_desc::DescriptorValue(serde_json::json!(60.0)));
    fov.attributes.push(acacia_api_desc::FieldAttribute {
        name: ANGLE_ATTR.to_string(),
        arguments: serde_json::json!({ "max": 180 }),
    });
    let mut planes = acacia_api_desc::FieldDescriptor::new(
        "planes",
        FieldType::Array {
            element: Box::new(FieldType::F32),
        },
    )
    .with_display_name("Planes");
    planes.default_value = Some(acacia_api_desc::DescriptorValue(serde_json::json!([0.1, 100.0])));
    camera.fields = vec![near, far, fov, planes];
    camera
}

fn camera3d_session() -> (EditorSession, Arc<Mutex<Vec<String>>>) {
    let mut state = EditorState::default();
    state.set_project("Cam", "/tmp/component-editor-cam", "Loaded");
    let mut manifest = acacia_api_manifest::DescriptorManifest::default();
    manifest.components.push(camera3d_descriptor());
    state.set_component_manifest(manifest);
    state.set_nodes(vec![Node::new("a", "A"), Node::new("b", "B")]);
    state.select_node("a");
    let mut session = EditorSession::from_state(state);
    let editor = Camera3DEditor::default();
    let calls = editor.calls.clone();
    session.replace_component_editors([(CAMERA3D_KEY.to_string(), true)], Some(Box::new(editor)));
    session.replace_field_drawers([(ANGLE_ATTR.to_string(), true)]);
    (session, calls)
}

fn only_the_selection_is_undoable(session: &EditorSession) -> bool {
    session.snapshot().undo_label == "Select node A"
}

fn camera_field(session: &EditorSession, node_id: &str, field: &str) -> Option<acacia_binary::Value> {
    session
        .snapshot()
        .nodes
        .iter()
        .find(|node| node.id == node_id)?
        .components
        .get("Camera3D")?
        .get(field)
        .cloned()
}

fn camera_row_stamp(session: &EditorSession, field: &str) -> String {
    let snapshot = session.snapshot();
    InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot))
        .rows
        .into_iter()
        .find(|row| !row.script && row.component == "Camera3D" && row.field_key == field)
        .unwrap()
        .stamp
}

#[test]
fn engine_component_editor_runs_hooks_gui_sections_and_frame_bounds() {
    let (mut session, calls) = camera3d_session();

    let attached = session.attach_component_to_node("a", "Camera3D");
    assert!(attached.is_success(), "{}", attached.message);
    assert_eq!(*calls.lock().unwrap(), ["added 0.1 100"]);
    assert_eq!(
        camera_field(&session, "a", "near"),
        Some(acacia_binary::Value::Float(0.5))
    );
    assert!(session.undo().is_success());
    assert_eq!(camera_field(&session, "a", "near"), None);
    assert!(only_the_selection_is_undoable(&session));
    assert!(session.redo().is_success());
    assert_eq!(
        camera_field(&session, "a", "near"),
        Some(acacia_binary::Value::Float(0.5))
    );

    let editor_section = ComponentEditorSection {
        node_id: "a".to_string(),
        node_ids: vec!["a".to_string()],
        component_type: CAMERA3D_KEY.to_string(),
        field: None,
    };
    let drawer_section = ComponentEditorSection {
        field: Some(crate::session::DrawnField {
            path: "fov".to_string(),
            label: "Fov".to_string(),
            attribute: ANGLE_ATTR.to_string(),
            arguments: serde_json::json!({ "max": 180 }),
        }),
        ..editor_section.clone()
    };
    assert_eq!(
        session.component_editor_sections(),
        vec![editor_section.clone(), drawer_section.clone()]
    );
    session.set_component_editor_guis(vec![
        ComponentEditorGui {
            section: editor_section.clone(),
            document: Some("assets/editor/Camera3D.html".to_string()),
            default_fields: Some(DefaultFields::AfterDocument),
            instance: 1,
        },
        ComponentEditorGui {
            section: drawer_section.clone(),
            document: Some("assets/editor/Angle.html".to_string()),
            default_fields: None,
            instance: 1,
        },
    ]);
    let snapshot = session.snapshot();
    let panel = InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot));
    let camera_guis: Vec<(&str, bool)> = panel
        .rows
        .iter()
        .filter(|row| row.editor_kind == "component-gui" && row.component == "Camera3D")
        .map(|row| (row.field_key.as_str(), row.script))
        .collect();
    assert_eq!(
        camera_guis,
        vec![
            (editor_section.id().as_str(), false),
            (drawer_section.id().as_str(), false),
        ]
    );

    let refused = session.edit_inspector_field(&camera_row_stamp(&session, "far"), InspectorFieldEdit::Value("0.2"));
    assert!(!refused.is_success());
    assert_eq!(refused.error_kind, Some(EditorCommandErrorKind::Validation));
    assert_eq!(
        camera_field(&session, "a", "far"),
        Some(acacia_binary::Value::Float(100.0))
    );

    let fixed = session.edit_inspector_field(&camera_row_stamp(&session, "far"), InspectorFieldEdit::Value("900"));
    assert!(fixed.is_success(), "{}", fixed.message);
    assert_eq!(
        camera_field(&session, "a", "far"),
        Some(acacia_binary::Value::Float(500.0))
    );
    assert_eq!(
        camera_field(&session, "a", "fov"),
        Some(acacia_binary::Value::Float(50.0))
    );
    assert_eq!(
        camera_field(&session, "a", "planes"),
        Some(acacia_binary::Value::Array(vec![
            acacia_binary::Value::Float(0.5),
            acacia_binary::Value::Float(500.0),
        ]))
    );
    assert_eq!(
        session.component_editor_frame_bounds("a"),
        Some(Aabb3D::from_center_half_extents(
            Vector3::ZERO,
            Vector3::new(1.0, 1.0, 5.0)
        ))
    );

    assert!(session.attach_component_to_node("b", "Camera3D").is_success());
    session.select_nodes(&["a".to_string(), "b".to_string()]);
    assert_eq!(session.component_editor_sections().len(), 2);
    assert_eq!(session.component_editor_sections()[0].node_ids, vec!["a", "b"]);
    session.replace_component_editors([(CAMERA3D_KEY.to_string(), false)], None);
    assert!(session.component_editor_sections().is_empty());
}

#[test]
fn on_added_runs_on_create_node_with_preset_and_mesh_presets_in_one_undo_step() {
    let mut state = EditorState::default();
    state.set_project("Cam", "/tmp/component-editor-create", "Loaded");
    state.new_world("assets/worlds/main.acacia");
    let mut manifest = acacia_api_manifest::DescriptorManifest::default();
    manifest.components.push(camera3d_descriptor());
    let mut mesh_filter = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.render3d.MeshFilter").unwrap(),
        "MeshFilter",
        "Mesh Filter",
        acacia_api_desc::ComponentCategory::Custom("rendering".to_string()),
        acacia_api_desc::ComponentClassification::authoring(),
        acacia_api_desc::ComponentDimension::Any,
    );
    mesh_filter
        .fields
        .push(acacia_api_desc::FieldDescriptor::new("Mesh", FieldType::String));
    let mut mesh_renderer = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.render3d.MeshRenderer").unwrap(),
        "MeshRenderer",
        "Mesh Renderer",
        acacia_api_desc::ComponentCategory::Custom("rendering".to_string()),
        acacia_api_desc::ComponentClassification::authoring(),
        acacia_api_desc::ComponentDimension::Any,
    );
    let mut shadow_bias = acacia_api_desc::FieldDescriptor::new("shadow_bias", FieldType::F32);
    shadow_bias.default_value = Some(acacia_api_desc::DescriptorValue(serde_json::json!(0.0)));
    mesh_renderer.fields.push(shadow_bias);
    manifest.components.push(mesh_filter);
    manifest.components.push(mesh_renderer);
    state.set_component_manifest(manifest);
    state.set_nodes(vec![Node::new("a", "A")]);
    state.select_node("a");

    #[derive(Debug, Default)]
    struct PresetOnAddedEditor {
        calls: Arc<Mutex<Vec<String>>>,
    }

    impl ComponentEditorHooks for PresetOnAddedEditor {
        fn run(
            &mut self,
            hook: ComponentEditorHook<'_>,
            target: &ComponentEditorTarget<'_>,
        ) -> Result<ComponentEditorOutcome, ComponentEditorHookError> {
            let mut outcome = ComponentEditorOutcome::default();
            if hook == ComponentEditorHook::Added {
                self.calls.lock().unwrap().push(target.component_type.to_owned());
                if target.component_type == CAMERA3D_KEY {
                    outcome.edits.push(ComponentFieldEdit {
                        path: "near".to_string(),
                        value: crate::session::ComponentFieldEditValue::Text("0.5".to_string()),
                    });
                } else if target.component_type == "acacia.render3d.MeshRenderer" {
                    outcome.edits.push(ComponentFieldEdit {
                        path: "shadow_bias".to_string(),
                        value: crate::session::ComponentFieldEditValue::Text("0.25".to_string()),
                    });
                }
            }
            Ok(outcome)
        }
    }

    let mut session = EditorSession::from_state(state);
    let editor = PresetOnAddedEditor::default();
    let calls = editor.calls.clone();
    session.replace_component_editors(
        [
            (CAMERA3D_KEY.to_string(), false),
            ("acacia.render3d.MeshRenderer".to_string(), false),
        ],
        Some(Box::new(editor)),
    );

    let (result, created_id) = session.create_node_with_preset("Camera 3D", &["Camera3D"], NodeDimension::D3);
    assert!(result.is_success(), "{}", result.message);
    let created_id = created_id.expect("preset create returns the new node id");
    assert_ne!(
        created_id, "a",
        "must return the created node id, not the old selection"
    );
    assert_eq!(session.snapshot().selected_node_id, created_id);
    assert_eq!(
        camera_field(&session, &created_id, "near"),
        Some(acacia_binary::Value::Float(0.5))
    );
    assert_eq!(*calls.lock().unwrap(), [CAMERA3D_KEY]);
    assert!(session.undo().is_success());
    assert!(!session.snapshot().nodes.iter().any(|node| node.id == created_id));
    assert_eq!(session.snapshot().selected_node_id, "a");
    assert!(only_the_selection_is_undoable(&session));

    calls.lock().unwrap().clear();
    let (result, mesh_id) =
        session.create_mesh_node_for_existing_asset("Hero", "mesh-asset-1", crate::state::NewNodeParent::TopLevel);
    assert!(result.is_success(), "{}", result.message);
    let mesh_id = mesh_id.expect("mesh preset returns the new node id");
    assert_ne!(mesh_id, "a");
    assert_eq!(session.snapshot().selected_node_id, mesh_id);
    assert_eq!(
        session
            .snapshot()
            .nodes
            .iter()
            .find(|node| node.id == mesh_id)
            .unwrap()
            .components["MeshRenderer"]["shadow_bias"],
        acacia_binary::Value::Float(0.25)
    );
    assert_eq!(*calls.lock().unwrap(), ["acacia.render3d.MeshRenderer"]);
    assert!(session.undo().is_success());
    assert!(!session.snapshot().nodes.iter().any(|node| node.id == mesh_id));
    assert_eq!(session.snapshot().selected_node_id, "a");
    assert!(only_the_selection_is_undoable(&session));

    calls.lock().unwrap().clear();
    let (result, drop_id) = session.create_mesh_node_for_existing_asset_at("Drop", "mesh-asset-2", [1.0, 2.0, 3.0]);
    assert!(result.is_success(), "{}", result.message);
    let drop_id = drop_id.expect("drop mesh preset returns the new node id");
    assert_ne!(drop_id, "a");
    assert_eq!(session.snapshot().selected_node_id, drop_id);
    assert_eq!(
        session
            .snapshot()
            .nodes
            .iter()
            .find(|node| node.id == drop_id)
            .unwrap()
            .components["MeshRenderer"]["shadow_bias"],
        acacia_binary::Value::Float(0.25)
    );
    assert_eq!(*calls.lock().unwrap(), ["acacia.render3d.MeshRenderer"]);
    assert!(session.undo().is_success());
    assert!(!session.snapshot().nodes.iter().any(|node| node.id == drop_id));
    assert_eq!(session.snapshot().selected_node_id, "a");
    assert!(only_the_selection_is_undoable(&session));
}
