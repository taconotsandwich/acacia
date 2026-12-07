use acacia_core::NodePose3D;
use acacia_editor_rs::PropertyValue;
use glam::{Quat, Vec3};
use serde_json::json;

use super::{
    fields::Fields,
    geometry::{Pose, Ray},
    gizmo::{self, Gizmo},
    handle::{Drag, FieldValue, Handle, pick},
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

/// A ray straight down +Z through `point`.
pub(super) fn ray_through(point: Vec3) -> Ray {
    let origin = point - Vec3::Z * 20.0;
    Ray::new(origin.to_array(), Vec3::Z.to_array()).unwrap()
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
fn a_ray_finds_its_nearest_point_on_a_line_and_crosses_a_plane() {
    let ray = ray_through(Vec3::new(3.0, 1.0, 0.0));
    assert!((ray.nearest_on_line(Vec3::ZERO, Vec3::X).unwrap() - 3.0).abs() < 1e-5);
    assert_eq!(ray.nearest_on_line(Vec3::ZERO, Vec3::Z), None);
    assert!(near(
        ray.on_plane(Vec3::ZERO, Vec3::Z).unwrap(),
        Vec3::new(3.0, 1.0, 0.0)
    ));
    assert_eq!(ray.on_plane(Vec3::ZERO, Vec3::X), None);
    assert!((ray.distance_to(Vec3::new(3.0, 3.0, 5.0)) - 2.0).abs() < 1e-5);
    assert!(Ray::new([0.0; 3], [0.0; 3]).is_none());
}

#[test]
fn a_pose_composes_through_its_ancestors() {
    let turned = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    let own = NodePose3D {
        position: Vec3::new(1.0, 0.0, 0.0),
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };
    let parent = NodePose3D {
        position: Vec3::new(0.0, 5.0, 0.0),
        rotation: turned,
        scale: Vec3::splat(2.0),
    };
    let pose = Pose::composed([own, parent]);
    assert!(near(pose.position, Vec3::new(0.0, 5.0, -2.0)));
    assert!(pose.rotation.angle_between(turned) < 1e-3);
    assert!(near(pose.point(Vec3::X), Vec3::new(0.0, 5.0, -3.0)));
}

#[test]
fn pick_takes_the_nearest_handle_within_reach() {
    let handle_at = |path: &str, x: f32| Handle {
        component: source::SOURCE,
        path: path.to_owned(),
        at: Vec3::new(x, 0.0, 0.0),
        drag: Drag::Distance {
            origin: Vec3::ZERO,
            axis: Vec3::X,
            min: 0.0,
            max: 10.0,
        },
    };
    let handles = [handle_at("Near", 1.0), handle_at("Far", 1.2)];
    let ray = ray_through(Vec3::new(1.15, 0.0, 0.0));
    assert_eq!(pick(&handles, ray).unwrap().path, "Far");
    assert_eq!(pick(&handles, ray_through(Vec3::new(5.0, 0.0, 0.0))), None);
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
    let value = PropertyValue::from(FieldValue::Scalar(0.1)).as_f64();
    assert_eq!(value, Some(0.1));
}

mod window_tests {
    use std::cell::{Cell, RefCell};
    use std::collections::{BTreeMap, BTreeSet};
    use std::rc::Rc;

    use acacia_editor_protocol::routes::api;
    use acacia_editor_rs::native::{HostRequest, PresentationOperation};
    use acacia_editor_rs::ui::{
        UiActionBatch, UiActionCursor, UiActionEvent, UiCommandResult, UiCommandResultValue, UiCommandResultValueData,
        UiDirectResult, UiDocumentInstanceId, UiElementId, UiMessage, UiMessageRootKind, UiMessageWriter,
        UiOptionActionReadError, UiPresentationCommandData, UiPropertyId, UiPropertyValueData,
    };
    use acacia_editor_rs::{LinkedEditorSession, LinkedEditors, Value, json};

    const STONE_MATERIAL_BASE64: &str =
        "dHlwZSA9ICJhY2FjaWEuYXVkaW8uYXVkaW9zdXJmYWNlbWF0ZXJpYWwiCm5hbWUgPSAic3RvbmUiCg==";

    fn empty_actions(cursor: u64) -> Vec<u8> {
        let mut writer = UiMessageWriter::new(UiMessageRootKind::ActionBatch);
        let events = writer.push_list::<UiActionEvent>(&[]).unwrap();
        writer
            .finish(&UiActionBatch {
                first_cursor: UiActionCursor::new(cursor),
                next_cursor: UiActionCursor::new(cursor),
                error: UiOptionActionReadError::none(),
                events,
            })
            .unwrap()
    }

    fn execute(
        message: &[u8],
        elements: &mut Vec<String>,
        texts: &mut BTreeMap<String, String>,
        ready: bool,
    ) -> Result<Vec<u8>, String> {
        let parsed = UiMessage::parse(message).unwrap();
        let commands = parsed.presentation_commands().unwrap();
        let id = commands[0].command().unwrap();
        let value = match commands[0].data().unwrap() {
            UiPresentationCommandData::TryGetDocumentInstance(_) => {
                UiCommandResultValue::new(UiCommandResultValueData::DocumentInstance(UiDocumentInstanceId::new(1)))
            }
            UiPresentationCommandData::TryFindElement(find) => {
                if !ready {
                    UiCommandResultValue::none()
                } else {
                    let authored = parsed.string(find.authored_id).unwrap().to_owned();
                    let index = match elements.iter().position(|known| *known == authored) {
                        Some(index) => index,
                        None => {
                            elements.push(authored);
                            elements.len() - 1
                        }
                    };
                    let slot = u64::try_from(index).unwrap() + 1;
                    UiCommandResultValue::new(UiCommandResultValueData::Element(UiElementId::new(slot, 1)))
                }
            }
            UiPresentationCommandData::TrySet(set) if set.property == UiPropertyId::TEXT => {
                if let Ok(UiPropertyValueData::String(text)) = set.value.data() {
                    let index = usize::try_from(set.element.slot).unwrap() - 1;
                    let text = parsed.string(text).unwrap().to_owned();
                    texts.insert(elements[index].clone(), text);
                }
                UiCommandResultValue::none()
            }
            _ => UiCommandResultValue::none(),
        };
        let mut writer = UiMessageWriter::new(UiMessageRootKind::DirectResult);
        let results = writer.push_list(&[UiCommandResult::served(id, value)]).unwrap();
        Ok(writer.finish(&UiDirectResult { results }).unwrap())
    }

    #[test]
    fn spatial_window_creates_gui_and_updates_open_material() {
        crate::initialize_editor_registry();
        let elements = Rc::new(RefCell::new(Vec::<String>::new()));
        let texts = Rc::new(RefCell::new(BTreeMap::<String, String>::new()));
        let ready = Rc::new(Cell::new(true));
        let tokens = Cell::new(1_u64 << 62);

        let elements_ref = Rc::clone(&elements);
        let texts_ref = Rc::clone(&texts);
        let ready_ref = Rc::clone(&ready);

        let host = Box::new(move |request| match request {
            HostRequest::Editor { api, arguments } => match api.as_str() {
                api::ASSETS_EDITOR_ASSETS_SEARCH => Ok(json!({ "assets": [] })),
                api::ASSETS_EDITOR_ASSETS_GET_SOURCE_REVISION => Ok(json!("r1")),
                api::ASSETS_EDITOR_ASSETS_READ_BYTES => {
                    if arguments["id"].as_str() == Some("stone") {
                        Ok(json!(STONE_MATERIAL_BASE64))
                    } else {
                        Err(format!("No asset '{}'", arguments["id"]))
                    }
                }
                _ => Err(format!("No route '{api}'")),
            },
            HostRequest::ClaimToken => Ok(json!(tokens.replace(tokens.get() + 1))),
            HostRequest::Presentation {
                operation: PresentationOperation::ReadActions { cursor },
                ..
            } => Ok(json!(empty_actions(cursor).as_slice())),
            HostRequest::Presentation {
                operation: PresentationOperation::Execute { message },
                ..
            } => execute(
                &message,
                &mut elements_ref.borrow_mut(),
                &mut texts_ref.borrow_mut(),
                ready_ref.get(),
            )
            .map(|result| json!(result)),
            HostRequest::PluginFunction { .. } => Err("No plugin function".into()),
        });

        let session = LinkedEditorSession::default();
        let plugins = BTreeSet::from([env!("CARGO_CRATE_NAME").to_owned()]);
        let failures = session.initialize(&plugins, None, &Value::Null, host).unwrap();
        assert_eq!(failures, json!([]));

        let window = "acacia-audio.spatial";
        session.call("windowOpen", &json!(window)).unwrap();
        let snapshot = session.call("windowSnapshot", &Value::Null).unwrap();
        assert_eq!(
            snapshot["open"][window]["document"].as_str(),
            Some("package://acacia-audio/spatial/spatial.html")
        );

        session.call("windowVisibility", &json!([window])).unwrap();
        session.call("windowPresent", &json!({ window: 1 })).unwrap();

        ready.set(false);
        session
            .call(
                "windowAssetOpened",
                &json!({ "id": window, "asset": "stone", "path": "assets/audio/stone.acaciadata" }),
            )
            .unwrap();
        assert_eq!(texts.borrow().get("audio-doc-status"), None);

        ready.set(true);
        session.call("windowUpdate", &json!(0.0)).unwrap();
        session.call("windowUpdate", &json!(200.0)).unwrap();
        assert_eq!(
            texts.borrow().get("audio-doc-status").map(String::as_str),
            Some("Saved")
        );
    }
}
