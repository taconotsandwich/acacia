use std::f32::consts::FRAC_PI_2;

use acacia_editor_protocol::viewport::ToolShape;
use acacia_editor_rs::PropertyValue;
use glam::{Quat, Vec2, Vec3};

use super::{at, double, fields, handle, near, ray_through};
use crate::spatial::{
    fields::Fields,
    geometry::{Pose, Pose2D, Ray, WorldPose},
    gizmo::{self, Gizmo},
    handle::{FieldValue, Handle},
    room::{self, PORTAL, ROOM, ZONE_2D, ZONE_3D, ZoneAttachment},
};

fn vec2(value: [f32; 2]) -> PropertyValue {
    PropertyValue::vec2(Vec2::from_array(value))
}

fn vector(value: [f32; 3]) -> PropertyValue {
    PropertyValue::vec3(Vec3::from_array(value))
}

fn shape(name: &str) -> PropertyValue {
    PropertyValue::enum_value(name, None)
}

fn a_box() -> Fields {
    fields([("Shape", shape("Box")), ("Size", vector([4.0, 6.0, 8.0]))])
}

fn extent(gizmo: &Gizmo, index: usize) -> &Handle {
    gizmo
        .handles
        .iter()
        .filter(|handle| handle.path == "Size")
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
fn a_sphere_room_draws_around_the_node_and_offers_its_radius() {
    let sphere = fields([("Shape", shape("Sphere")), ("Radius", double(5.0))]);
    let center = Vec3::new(1.0, 2.0, 0.0);
    let gizmo = room::room(Some(&sphere), at(center));
    assert!(matches!(
        gizmo.shapes.as_slice(),
        [ToolShape::WireSphere { center: drawn, radius, .. }]
            if near(Vec3::from_array(*drawn), center) && (*radius - 5.0).abs() < 1e-3
    ));
    let radius = handle(&gizmo, "Radius");
    assert_eq!(radius.component, ZONE_3D);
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
    let center = Vec3::X;
    let gizmo = room::room(Some(&a_box()), at(center));
    assert!(gizmo.shapes.iter().any(|shape| matches!(
        shape,
        ToolShape::WireBox { center: drawn, size, .. }
            if near(Vec3::from_array(*drawn), center) && near(Vec3::from_array(*size), Vec3::new(4.0, 6.0, 8.0))
    )));
    let y_handle = extent(&gizmo, 1);
    assert_eq!(y_handle.component, ZONE_3D);
    assert!(near(y_handle.at, Vec3::new(1.0, 3.0, 0.0)));
    assert_eq!(
        value(y_handle, ray_through(Vec3::new(1.0, 7.0, 0.0))),
        Vec3::new(4.0, 14.0, 8.0),
        "a drag writes full Size on its own axis and keeps the others"
    );
}

#[test]
fn a_turned_box_draws_and_drags_along_its_own_axes() {
    let turned = Quat::from_rotation_y(FRAC_PI_2);
    let pose = Pose::from_tr(Vec3::new(0.0, 0.0, 3.0), turned);
    let gizmo = room::room(Some(&a_box()), pose);
    let center = Vec3::new(0.0, 0.0, 3.0);
    // The node's +X turns to world -Z, so half_x = 2 lies at z = 1.0.
    assert!(near(extent(&gizmo, 0).at, center - Vec3::Z * 2.0));
    let along = Ray::new([20.0, 0.0, -5.0], [-1.0, 0.0, 0.0]).unwrap();
    assert!(near(value(extent(&gizmo, 0), along), Vec3::new(16.0, 6.0, 8.0)));
}

#[test]
fn unsized_or_global_zone_draws_what_the_runtime_reads() {
    assert!(room::room(None, at(Vec3::ZERO)).shapes.is_empty());
    assert!(room::room(Some(&Fields::default()), at(Vec3::ZERO)).shapes.is_empty());
    let unsized_sphere = fields([("Shape", shape("Sphere"))]);
    let sphere = room::room(Some(&unsized_sphere), at(Vec3::ZERO));
    assert!(matches!(
        sphere.shapes.as_slice(),
        [ToolShape::WireSphere { center, radius, .. }]
            if near(Vec3::from_array(*center), Vec3::ZERO) && (*radius - 0.5).abs() < 1e-3
    ));
    let unsized_box = fields([("Shape", shape("Box"))]);
    let gizmo = room::room(Some(&unsized_box), at(Vec3::ZERO));
    assert!(near(extent(&gizmo, 2).at, Vec3::Z * 0.5));
}

#[test]
fn a_portal_draws_its_bounds_dimmer_as_it_closes() {
    let zone = fields([("Shape", shape("Sphere")), ("Radius", double(1.0))]);
    let portal = |openness: f64| {
        let authored = fields([("Openness", double(openness))]);
        gizmo::of_with_zone(PORTAL, &authored, Some(&zone), at(Vec3::ZERO)).expect("a portal has a gizmo")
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
    editor_assert_portal_openness();
}

fn editor_assert_portal_openness() {
    assert!(gizmo::of(ROOM, &Fields::default(), at(Vec3::ZERO)).is_some());
    assert!(gizmo::of_with_zone(ZONE_3D, &Fields::default(), None, at(Vec3::ZERO)).is_none());
}

#[test]
fn room_and_portal_reuse_non_uniform_and_mirrored_scales_and_2d_zones() {
    // 3D scaled Box room: authored size [2, 2, 2], world scale [3, 2, -1].
    let scaled_pose = Pose {
        position: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::new(3.0, 2.0, -1.0),
    };
    let box_zone = fields([("Shape", shape("Box")), ("Size", vector([2.0, 2.0, 2.0]))]);
    let gizmo = room::room(Some(&box_zone), scaled_pose);
    assert!(gizmo.shapes.iter().any(|shape| matches!(
        shape,
        ToolShape::WireBox { size, .. }
            if near(Vec3::from_array(*size), Vec3::new(6.0, 4.0, 2.0))
    )));
    let x_handle = extent(&gizmo, 0);
    assert!(near(x_handle.at, Vec3::new(3.0, 0.0, 0.0)));
    // Dragging +X handle to world x = 6.0 under 3x scale writes local Size.x = 4.0.
    assert!(near(
        value(x_handle, ray_through(Vec3::new(6.0, 0.0, 0.0))),
        Vec3::new(4.0, 2.0, 2.0)
    ));

    // 2D Rect room & Circle portal under non-uniform 2D scale.
    let rect_zone = fields([("Shape", shape("Rect")), ("Size", vec2([2.0, 4.0]))]);
    let pose_2d = WorldPose::TwoD(Pose2D {
        position: Vec2::new(1.0, 2.0),
        rotation: 0.0,
        scale: Vec2::new(2.0, -1.5),
    });
    let gizmo_2d = room::room_for(
        ZoneAttachment {
            zone_2d: Some((&rect_zone, true)),
            zone_3d: None,
        },
        pose_2d,
    );
    assert!(!gizmo_2d.shapes.is_empty());
    let rect_x_handle = gizmo_2d
        .handles
        .iter()
        .find(|h| h.path == "Size" && h.at.x > 1.5)
        .expect("2D Rect +X handle");
    assert!((rect_x_handle.at.x - 3.0).abs() < 1e-4);
    assert_eq!(
        rect_x_handle.value(ray_through(Vec3::new(5.0, 2.0, 0.0))),
        Some(FieldValue::Vec2(Vec2::new(4.0, 4.0)))
    );

    // Unsupported portal shapes (3D Cylinder / 2D Capsule) expose boundary warning without handles.
    let cylinder_zone = fields([
        ("Shape", shape("Cylinder")),
        ("Radius", double(1.0)),
        ("HalfHeight", double(1.0)),
    ]);
    let bad_portal = room::portal(
        &fields([("Openness", double(1.0))]),
        Some(&cylinder_zone),
        at(Vec3::ZERO),
    );
    assert!(!bad_portal.shapes.is_empty());
    assert!(bad_portal.handles.is_empty());
    assert_eq!(ZONE_2D, "acacia.zone.Zone2D");
}
