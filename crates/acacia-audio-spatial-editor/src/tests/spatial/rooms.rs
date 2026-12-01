use std::f32::consts::FRAC_PI_2;

use acacia_editor_protocol::viewport::ToolShape;
use acacia_editor_rs::PropertyValue;
use glam::{Quat, Vec3};

use super::{at, double, fields, handle, near, ray_through};
use crate::spatial::{
    fields::Fields,
    geometry::{Pose, Ray},
    gizmo::{self, Gizmo},
    handle::{FieldValue, Handle},
    room::{self, PORTAL, ROOM},
};

fn vector(value: [f32; 3]) -> PropertyValue {
    PropertyValue::vec3(Vec3::from_array(value))
}

fn shape(name: &str) -> PropertyValue {
    PropertyValue::enum_value(name, None)
}

fn a_box() -> Fields {
    fields([
        ("BoundsShape", shape("Box")),
        ("BoundsCenter", vector([1.0, 0.0, 0.0])),
        ("BoundsHalfExtents", vector([2.0, 3.0, 4.0])),
        ("BoundsRotation", PropertyValue::quat(Quat::IDENTITY)),
    ])
}

fn extent(gizmo: &Gizmo, index: usize) -> &Handle {
    gizmo
        .handles
        .iter()
        .filter(|handle| handle.path == "BoundsHalfExtents")
        .nth(index)
        .expect("a box has an extent handle per axis")
}

fn value(handle: &Handle, ray: Ray) -> Vec3 {
    match handle.value(ray) {
        Some(FieldValue::Vector(value)) => value,
        other => panic!("not a vector: {other:?}"),
    }
}

#[test]
fn a_sphere_room_draws_around_its_center_and_offers_its_radius() {
    let sphere = fields([
        ("BoundsShape", shape("Sphere")),
        ("BoundsCenter", vector([0.0, 2.0, 0.0])),
        ("BoundsRadius", double(5.0)),
    ]);
    let gizmo = room::room(&sphere, at(Vec3::X));
    let center = Vec3::new(1.0, 2.0, 0.0);
    assert!(matches!(
        gizmo.shapes.as_slice(),
        [ToolShape::WireSphere { center: drawn, radius, .. }]
            if near(Vec3::from_array(*drawn), center) && (*radius - 5.0).abs() < 1e-3
    ));
    let radius = handle(&gizmo, "BoundsRadius");
    assert!(near(radius.at, center + Vec3::X * 5.0));
    assert_eq!(
        radius.value(ray_through(Vec3::new(9.0, 2.0, 0.0))),
        Some(FieldValue::Scalar(8.0))
    );
    assert_eq!(
        radius.value(ray_through(Vec3::new(-9.0, 2.0, 0.0))),
        Some(FieldValue::Scalar(0.01)),
        "the runtime refuses bounds with no size"
    );
}

#[test]
fn a_box_room_draws_twelve_edges_and_offers_each_extent() {
    let gizmo = room::room(&a_box(), at(Vec3::ZERO));
    assert!(matches!(
        gizmo.shapes.as_slice(),
        [ToolShape::WireBox { center, size, .. }]
            if near(Vec3::from_array(*center), Vec3::X) && near(Vec3::from_array(*size), Vec3::new(4.0, 6.0, 8.0))
    ));
    assert!(near(extent(&gizmo, 1).at, Vec3::new(1.0, 3.0, 0.0)));
    assert_eq!(
        value(extent(&gizmo, 1), ray_through(Vec3::new(1.0, 7.0, 0.0))),
        Vec3::new(2.0, 7.0, 4.0),
        "a drag writes its own axis and keeps the others"
    );
}

#[test]
fn a_turned_box_draws_and_drags_along_its_own_axes() {
    let turned = Quat::from_rotation_y(FRAC_PI_2);
    let pose = Pose {
        position: Vec3::new(0.0, 0.0, 4.0),
        rotation: turned,
    };
    let gizmo = room::room(&a_box(), pose);
    // The node's X turns to world -Z, and its center goes with it.
    let center = Vec3::new(0.0, 0.0, 3.0);
    assert!(near(handle(&gizmo, "BoundsCenter").at, center));
    assert!(near(extent(&gizmo, 0).at, center - Vec3::Z * 2.0));
    let along = Ray::new([20.0, 0.0, -5.0], [-1.0, 0.0, 0.0]).unwrap();
    assert!(near(value(extent(&gizmo, 0), along), Vec3::new(8.0, 3.0, 4.0)));
}

#[test]
fn the_box_rotation_turns_it_inside_the_node() {
    let own = Quat::from_rotation_y(FRAC_PI_2);
    let turned = fields([
        ("BoundsShape", shape("Box")),
        ("BoundsHalfExtents", vector([2.0, 3.0, 4.0])),
        ("BoundsRotation", PropertyValue::quat(own)),
    ]);
    let gizmo = room::room(&turned, at(Vec3::ZERO));
    assert!(near(extent(&gizmo, 0).at, Vec3::Z * -2.0));
}

#[test]
fn a_center_moves_across_the_plane_facing_the_pointer_in_the_nodes_space() {
    let pose = Pose {
        position: Vec3::new(1.0, 0.0, 0.0),
        rotation: Quat::from_rotation_y(FRAC_PI_2),
    };
    let gizmo = room::room(&a_box(), pose);
    let center = handle(&gizmo, "BoundsCenter");
    let moved = value(center, ray_through(center.at + Vec3::Y * 2.0));
    assert!(near(moved, Vec3::new(1.0, 2.0, 0.0)), "{moved:?}");
}

#[test]
fn bounds_with_no_size_draw_what_the_runtime_reads() {
    let sphere = room::room(&Fields::default(), at(Vec3::ZERO));
    assert!(matches!(
        sphere.shapes.as_slice(),
        [ToolShape::WireSphere { center, radius, .. }]
            if near(Vec3::from_array(*center), Vec3::ZERO) && (*radius - 10.0).abs() < 1e-3
    ));
    let unsized_box = fields([("BoundsShape", shape("Box"))]);
    let gizmo = room::room(&unsized_box, at(Vec3::ZERO));
    assert!(near(extent(&gizmo, 2).at, Vec3::Z * 5.0));
}

#[test]
fn a_portal_draws_its_bounds_dimmer_as_it_closes() {
    let portal = |openness: f64| {
        let authored = fields([("Openness", double(openness))]);
        gizmo::of(PORTAL, &authored, at(Vec3::ZERO)).expect("a portal has a gizmo")
    };
    let open = portal(1.0);
    let closed = portal(0.0);
    assert_eq!(open.handles, closed.handles);
    let (
        ToolShape::WireSphere { color: open_color, .. },
        ToolShape::WireSphere {
            color: closed_color, ..
        },
    ) = (&open.shapes[0], &closed.shapes[0])
    else {
        panic!("expected portal sphere shapes");
    };
    assert!(open_color[0] > closed_color[0]);
    assert!(gizmo::of(ROOM, &Fields::default(), at(Vec3::ZERO)).is_some());
}
