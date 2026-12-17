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
    let value = PropertyValue::from(FieldValue::Scalar(0.1)).as_float();
    assert_eq!(value, Some(0.1));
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
