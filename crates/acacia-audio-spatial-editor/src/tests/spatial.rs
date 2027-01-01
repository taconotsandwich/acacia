use acacia_core::engine::ToScript;
use acacia_core::{NodePose3D, Quaternion, Vector3};
use acacia_editor_rs::PropertyValue;
use glam::{Quat, Vec3};
use serde_json::json;

use super::{
    fields::Fields,
    geometry::Pose,
    gizmo::{self, Gizmo},
    handle::{FieldValue, Handle},
    scene, source,
};

#[path = "spatial/diagnostics.rs"]
mod diagnostics;
#[path = "spatial/emitters.rs"]
mod emitters;
#[path = "spatial/materials.rs"]
mod materials;
#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
#[path = "spatial/paths.rs"]
mod paths;
#[path = "spatial/reflections.rs"]
mod reflections;
#[path = "spatial/rooms.rs"]
mod rooms;
#[path = "spatial/sources.rs"]
mod sources;

pub(super) fn double(value: f64) -> PropertyValue {
    PropertyValue::float(value)
}

pub(super) fn fields<const N: usize>(values: [(&str, PropertyValue); N]) -> Fields {
    Fields::new(values.map(|(path, value)| (path.to_owned(), value)))
}

pub(super) fn at(position: Vec3) -> Pose {
    Pose::from_tr(position, Quat::IDENTITY)
}

pub(super) fn pos3(point: Vec3) -> acacia_editor_protocol::viewport::ToolHandleValue {
    acacia_editor_protocol::viewport::ToolHandleValue::Position3D {
        value: point.to_array(),
    }
}

pub(super) fn pos2(point: glam::Vec2) -> acacia_editor_protocol::viewport::ToolHandleValue {
    acacia_editor_protocol::viewport::ToolHandleValue::Position2D {
        value: point.to_array(),
    }
}

pub(super) fn handle<'a>(gizmo: &'a Gizmo, path: &str) -> &'a Handle {
    gizmo
        .handles
        .iter()
        .find(|handle| handle.path == path)
        .unwrap_or_else(|| panic!("no handle for {path}: {:?}", gizmo.handles))
}

pub(super) fn near(a: Vec3, b: Vec3) -> bool {
    a.distance(b) < 1e-3
}

#[test]
fn a_pose_composes_through_its_ancestors() {
    let turned = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    let own = NodePose3D {
        position: Vector3::new(1.0, 0.0, 0.0),
        rotation: Quaternion::IDENTITY,
        scale: Vector3::ONE,
    };
    let parent = NodePose3D {
        position: Vector3::new(0.0, 5.0, 0.0),
        rotation: turned.to_script(),
        scale: Vector3::splat(2.0),
    };
    let pose = Pose::composed([own, parent]);
    assert!(near(pose.position, Vec3::new(0.0, 5.0, -2.0)));
    assert!(pose.rotation.angle_between(turned) < 1e-3);
    assert!(near(pose.point(Vec3::X), Vec3::new(0.0, 5.0, -3.0)));
}

#[test]
fn inspected_components_read_their_fields() {
    let attached = scene::attached(&json!({
        "components": [{
            "schema": {"componentType": {"stableId": source::SOURCE}},
            "properties": [
                {"schema": {"path": "MaxDistance"}, "value": {"kind": "Value", "value": {"float": 12.5}}},
                {"schema": {"path": "ConeEnabled"}, "value": {"kind": "Value", "value": {"bool": true}}},
            ],
        }],
    }));
    assert_eq!(attached.len(), 1);
    assert_eq!(attached[0].component, source::SOURCE);
    assert_eq!(attached[0].fields.scalar("MaxDistance"), 12.5);
    assert!(attached[0].fields.flag("ConeEnabled"));
    assert_eq!(attached[0].fields.scalar("Missing"), 0.0);
    assert!(gizmo::of("acacia.audio.Other", &attached[0].fields, at(Vec3::ZERO)).is_none());
}

#[test]
fn a_dragged_value_is_stored_as_the_number_it_prints_as() {
    let value = PropertyValue::from(FieldValue::Scalar(0.1)).as_float();
    assert_eq!(value, Some(0.1));
}

#[test]
fn spatial_tool_declares_handles_and_writes_live_on_changed() {
    use std::cell::RefCell;
    use std::collections::BTreeSet;
    use std::rc::Rc;

    use acacia_editor_protocol::routes::api::{
        EDITOR_SESSION_INSPECTOR_INSPECT, EDITOR_SESSION_INSPECTOR_SET_VALUE, EDITOR_SESSION_SELECTION_ACTIVE,
        EDITOR_SESSION_WORLD_NODES_GET_NODE, EDITOR_SESSION_WORLD_NODES_GET_ROOT_NODES,
        EDITOR_SESSION_WORLD_NODES_GET_TRANSFORM3D,
    };
    use acacia_editor_protocol::viewport::{
        ToolDrawOutput, ToolHandleEvent, ToolHandleKind, ToolHandlePhase, ToolHandleValue, ToolModifiers,
    };
    use acacia_editor_rs::{CodeLoadReason, LinkedEditorSession, LinkedEditors, native::HostRequest};

    let writes = Rc::new(RefCell::new(Vec::<serde_json::Value>::new()));
    let writes_ref = Rc::clone(&writes);
    let host = Box::new(move |request| match request {
        HostRequest::Editor { api, arguments } => match api.as_str() {
            EDITOR_SESSION_SELECTION_ACTIVE => Ok(json!("src-node")),
            EDITOR_SESSION_WORLD_NODES_GET_NODE => Ok(json!({ "node": "src-node", "parent": null })),
            EDITOR_SESSION_WORLD_NODES_GET_ROOT_NODES => Ok(json!([])),
            EDITOR_SESSION_WORLD_NODES_GET_TRANSFORM3D => Ok(json!({
                "position": [2.0, 0.0, 0.0],
                "rotation": [0.0, 0.0, 0.0, 1.0],
                "scale": [1.0, 1.0, 1.0]
            })),
            EDITOR_SESSION_INSPECTOR_INSPECT => Ok(json!({
                "components": [{
                    "schema": { "componentType": { "stableId": source::SOURCE } },
                    "enabled": true,
                    "properties": [
                        {
                            "schema": { "path": "MinDistance" },
                            "value": { "kind": "Value", "value": { "float": 1.0 } }
                        },
                        {
                            "schema": { "path": "MaxDistance" },
                            "value": { "kind": "Value", "value": { "float": 10.0 } }
                        },
                        {
                            "schema": { "path": "ConeEnabled" },
                            "value": { "kind": "Value", "value": { "bool": false } }
                        }
                    ]
                }]
            })),
            EDITOR_SESSION_INSPECTOR_SET_VALUE => {
                writes_ref.borrow_mut().push(arguments);
                Ok(json!(null))
            }
            _ => Ok(json!(null)),
        },
        _ => Ok(json!(null)),
    });

    let session = LinkedEditorSession::default();
    let plugins = BTreeSet::from(["acacia_audio_spatial_editor".to_owned()]);
    assert_eq!(
        session
            .initialize(&plugins, None, &serde_json::Value::Null, CodeLoadReason::Initial, host)
            .unwrap(),
        json!([])
    );
    assert_eq!(
        session.call("activateTool", &json!("acacia-audio.spatial")).unwrap(),
        true
    );
    let view = json!({
        "viewProjection": glam::Mat4::IDENTITY.to_cols_array(),
        "size": [800.0, 600.0],
    });
    let drawn: ToolDrawOutput = serde_json::from_value(session.call("drawTool", &view).unwrap()).unwrap();
    assert_eq!(
        drawn.handles.len(),
        2,
        "expected declarative MinDistance and MaxDistance handles"
    );
    assert!(
        drawn.shapes.is_empty(),
        "cross segments must be replaced by declarative handles"
    );

    let max_handle = drawn
        .handles
        .iter()
        .find(|h| matches!(h.spec, ToolHandleKind::AxisSlider { position, .. } if (position[0] - 12.0).abs() < 1e-3))
        .expect("MaxDistance AxisSlider handle at x=12");

    for (phase, pos) in [
        (ToolHandlePhase::Started, [12.0, 0.0, 0.0]),
        (ToolHandlePhase::Changed, [17.0, 0.0, 0.0]),
        (ToolHandlePhase::Ended, [17.0, 0.0, 0.0]),
    ] {
        let ev = ToolHandleEvent {
            id: max_handle.id,
            phase,
            value: ToolHandleValue::Position3D { value: pos },
            modifiers: ToolModifiers::default(),
        };
        session.call("toolHandle", &serde_json::to_value(ev).unwrap()).unwrap();
    }
    assert_eq!(writes.borrow().len(), 1, "Changed must write MaxDistance live");
    assert_eq!(writes.borrow()[0]["path"], "MaxDistance");
}

mod window_tests {
    use acacia_editor_rs::{Value, json};

    use crate::editor::{Assets, Editor};

    const STONE_MATERIAL: &str = "type = \"acacia.audio.audiosurfacematerial\"\nname = \"stone\"\n";

    #[test]
    fn spatial_window_creates_gui_and_updates_open_material() {
        let assets = Assets::default().with("stone", "assets/audio/stone.acaciadata", STONE_MATERIAL);
        let editor = Editor::over(&assets).with_presenting();

        let window = "acacia-audio.spatial";
        editor.call("windowOpen", json!(window));
        let snapshot = editor.call("windowSnapshot", Value::Null);
        assert_eq!(
            snapshot["open"][window]["document"].as_str(),
            Some("package://acacia-audio/spatial/spatial.html")
        );

        editor.call("windowVisibility", json!([window]));
        editor.call("windowPresent", json!({ window: 1 }));

        editor.set_ready(false);
        editor.call(
            "windowAssetOpened",
            json!({ "id": window, "asset": "stone", "path": "assets/audio/stone.acaciadata" }),
        );
        assert_eq!(editor.shown("audio-doc-status"), None);

        editor.set_ready(true);
        editor.call("windowUpdate", json!(0.0));
        editor.call("windowUpdate", json!(200.0));
        assert_eq!(editor.shown("audio-doc-status").as_deref(), Some("Saved"));
    }
}
