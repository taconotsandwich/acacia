//! Tests covering all 5 `ZoneShape2D` & all 6 `ZoneShape3D` gizmos, exact parry-distance
//! falloff contours/hulls under non-uniform/mirrored transforms, drag handles, and shell tools.

use acacia_zone::{ZoneGeometry2D, ZoneGeometry3D, ZoneShape2D, ZoneShape3D};
use acacia_zone_editor::gizmos::geometry::{GizmoPrimitive, build_zone_2d_gizmos, build_zone_3d_gizmos};
use acacia_zone_editor::gizmos::handles::{
    EditedZoneProperty, Ray3D, ZoneHandleKind, build_handles_2d, build_handles_3d, drag_handle_2d, drag_handle_3d,
    pick_handle_2d, pick_handle_3d,
};
use acacia_zone_editor::gizmos::hull::{convex_hull_edges, marching_squares_2d};
use glam::{Quat, Vec2, Vec3};

fn all_2d_shapes() -> Vec<ZoneShape2D> {
    vec![
        ZoneShape2D::Rect {
            size: Vec2::new(6.0, 4.0),
        },
        ZoneShape2D::Circle { radius: 3.0 },
        ZoneShape2D::Capsule {
            radius: 1.5,
            half_height: 2.5,
        },
        // Concave L-shape polygon.
        ZoneShape2D::Polygon {
            points: vec![
                Vec2::new(-3.0, -3.0),
                Vec2::new(3.0, -3.0),
                Vec2::new(3.0, -0.5),
                Vec2::new(0.0, -0.5),
                Vec2::new(0.0, 3.0),
                Vec2::new(-3.0, 3.0),
            ],
        },
        ZoneShape2D::Global,
    ]
}

fn all_3d_shapes() -> Vec<ZoneShape3D> {
    vec![
        ZoneShape3D::Box {
            size: Vec3::new(6.0, 4.0, 8.0),
        },
        ZoneShape3D::Sphere { radius: 2.5 },
        ZoneShape3D::Capsule {
            radius: 1.25,
            half_height: 2.0,
        },
        ZoneShape3D::Cylinder {
            radius: 2.0,
            half_height: 3.0,
        },
        ZoneShape3D::ConvexHull {
            points: vec![
                Vec3::new(2.0, 0.0, 0.0),
                Vec3::new(-2.0, 0.0, 0.0),
                Vec3::new(0.0, 3.0, 0.0),
                Vec3::new(0.0, -3.0, 0.0),
                Vec3::new(0.0, 0.0, 1.5),
                Vec3::new(0.0, 0.0, -1.5),
            ],
        },
        ZoneShape3D::Global,
    ]
}

#[test]
fn all_2d_and_3d_shapes_emit_exact_boundary_and_falloff_gizmos_across_scales() {
    let trans_2d = Vec2::new(4.0, -2.5);
    let rot_2d = 0.65_f32;
    let scales_2d = [Vec2::ONE, Vec2::new(2.0, 0.5), Vec2::new(-1.5, 2.0)];

    for shape in all_2d_shapes() {
        for scale in scales_2d {
            let zero = build_zone_2d_gizmos(&shape, trans_2d, rot_2d, scale, 0.0, 1.0).unwrap();
            let falloff = build_zone_2d_gizmos(&shape, trans_2d, rot_2d, scale, 1.2, 1.0).unwrap();

            assert!(!zero.primitives.is_empty());
            assert!(!falloff.primitives.is_empty());
            if matches!(shape, ZoneShape2D::Global) {
                assert!(zero.is_global);
                assert!(!zero.has_falloff);
                assert!(zero.falloff_segments.is_empty());
                assert!(!zero.boundary_segments.is_empty());
                assert!(zero.primitives.iter().all(|p| matches!(p, GizmoPrimitive::Line { .. })));
            } else {
                assert!(!zero.is_global);
                assert!(!zero.has_falloff);
                assert!(zero.falloff_segments.is_empty());
                assert!(falloff.has_falloff);
                assert!(!falloff.boundary_segments.is_empty());
                assert!(!falloff.falloff_segments.is_empty());
            }
        }
    }

    let trans_3d = Vec3::new(-3.0, 5.0, 2.0);
    let rot_3d = Quat::from_euler(glam::EulerRot::YXZ, 0.7, 0.25, -0.3);
    let scales_3d = [Vec3::ONE, Vec3::new(1.8, 0.6, 1.2), Vec3::new(1.0, -2.0, 0.75)];

    for shape in all_3d_shapes() {
        for scale in scales_3d {
            let zero = build_zone_3d_gizmos(&shape, trans_3d, rot_3d, scale, 0.0).unwrap();
            let falloff = build_zone_3d_gizmos(&shape, trans_3d, rot_3d, scale, 1.0).unwrap();

            assert!(!zero.primitives.is_empty());
            assert!(!falloff.primitives.is_empty());
            if matches!(shape, ZoneShape3D::Global) {
                assert!(zero.is_global);
                assert!(!zero.has_falloff);
                assert!(!zero.boundary_segments.is_empty());
                assert!(
                    zero.primitives
                        .iter()
                        .any(|p| matches!(p, GizmoPrimitive::WireDisc { .. }))
                );
            } else {
                assert!(!zero.is_global);
                assert!(!zero.has_falloff);
                assert!(zero.falloff_segments.is_empty());
                assert!(falloff.has_falloff);
                assert!(falloff.falloff_segments.len() + falloff.primitives.len() > zero.primitives.len());
            }
        }
    }
}

#[test]
fn concave_polygon_falloff_matches_parry_distance_and_3d_hull_extracts_exact_manifold_edges() {
    let l_shape = ZoneShape2D::Polygon {
        points: vec![
            Vec2::new(-3.0, -3.0),
            Vec2::new(3.0, -3.0),
            Vec2::new(3.0, -0.5),
            Vec2::new(0.0, -0.5),
            Vec2::new(0.0, 3.0),
            Vec2::new(-3.0, 3.0),
        ],
    };
    let trans = Vec2::new(1.0, 2.0);
    let rot = 0.4;
    let scale = Vec2::new(1.5, -0.8);
    let blend = 1.25;
    let geom = ZoneGeometry2D::prepare(&l_shape, trans, rot, scale).unwrap();
    let gizmo = build_zone_2d_gizmos(&l_shape, trans, rot, scale, blend, 0.0).unwrap();
    assert!(!gizmo.falloff_segments.is_empty());
    for (a, b) in &gizmo.falloff_segments {
        let mid = (*a + *b) * 0.5;
        let dist = geom.project(mid).distance;
        assert!(
            (dist - blend).abs() < 0.2,
            "falloff contour midpoint {mid} has distance {dist}, expected ~{blend}"
        );
    }

    // Verify Marching Squares handles synthetic SDF grid cleanly.
    let circle_iso = marching_squares_2d(Vec2::splat(-3.0), Vec2::splat(3.0), 32, 32, 2.0, |p| p.length());
    assert!(!circle_iso.is_empty());

    // Octahedron hull has 6 vertices, 8 triangular faces, and 12 edges.
    let oct_points = vec![
        Vec3::X * 2.0,
        Vec3::NEG_X * 2.0,
        Vec3::Y * 3.0,
        Vec3::NEG_Y * 3.0,
        Vec3::Z * 1.5,
        Vec3::NEG_Z * 1.5,
    ];
    let edges = convex_hull_edges(&oct_points);
    assert_eq!(edges.len(), 12);

    // Non-uniform + negative scale keeps 3D geometry & gizmos valid.
    let hull_shape = ZoneShape3D::ConvexHull { points: oct_points };
    let hull_geom =
        ZoneGeometry3D::prepare(&hull_shape, Vec3::ZERO, Quat::IDENTITY, Vec3::new(1.5, -1.0, 2.0)).unwrap();
    assert!(!hull_geom.is_global());
    let hull_gizmo =
        build_zone_3d_gizmos(&hull_shape, Vec3::ZERO, Quat::IDENTITY, Vec3::new(1.5, -1.0, 2.0), 0.5).unwrap();
    assert!(!hull_gizmo.boundary_segments.is_empty());
    assert!(!hull_gizmo.falloff_segments.is_empty());
}

#[test]
fn zone_drag_handles_pick_and_update_2d_and_3d_shapes_and_blend_distance() {
    // Global shapes expose zero handles.
    assert!(build_handles_2d(&ZoneShape2D::Global, Vec2::ZERO, 0.0, Vec2::ONE, 1.0).is_empty());
    assert!(build_handles_3d(&ZoneShape3D::Global, Vec3::ZERO, Quat::IDENTITY, Vec3::ONE, 1.0).is_empty());

    // 2D Rect axis handle + blend handle.
    let rect = ZoneShape2D::Rect {
        size: Vec2::new(4.0, 2.0),
    };
    let handles_2d = build_handles_2d(&rect, Vec2::new(1.0, 0.0), 0.0, Vec2::ONE, 0.5);
    let right = handles_2d
        .iter()
        .find(|h| matches!(h.kind, ZoneHandleKind::RectSizeAxis { axis: 0, sign } if sign > 0.0))
        .expect("rect +X handle");
    let picked_2d = pick_handle_2d(&handles_2d, right.position + Vec2::new(0.05, 0.0), 0.25).unwrap();
    assert_eq!(picked_2d.path, right.path);
    let dragged_2d = drag_handle_2d(&picked_2d, right.position + Vec2::new(1.5, 0.0)).unwrap();
    assert_eq!(dragged_2d.path, "Size");
    assert!(
        matches!(dragged_2d.value, EditedZoneProperty::Vec2([w, h]) if (w - 7.0).abs() < 0.05 && (h - 2.0).abs() < 0.05)
    );

    // 3D Sphere radius handle + blend handle + ray pick.
    let sphere = ZoneShape3D::Sphere { radius: 2.0 };
    let handles_3d = build_handles_3d(&sphere, Vec3::ZERO, Quat::IDENTITY, Vec3::ONE, 1.0);
    let radius_h = handles_3d
        .iter()
        .find(|h| matches!(h.kind, ZoneHandleKind::Radius))
        .expect("sphere radius handle");
    let blend_h = handles_3d
        .iter()
        .find(|h| matches!(h.kind, ZoneHandleKind::BlendDistance))
        .expect("sphere blend handle");
    let pick_ray = Ray3D::new(
        (radius_h.position + Vec3::new(0.0, 5.0, 0.0)).to_array(),
        Vec3::NEG_Y.to_array(),
    )
    .unwrap();
    let picked_3d = pick_handle_3d(&handles_3d, &pick_ray, Some(Vec3::new(0.0, 5.0, 0.0))).unwrap();
    assert_eq!(picked_3d.path, radius_h.path);

    let drag_ray = Ray3D::new(
        (radius_h.position + Vec3::new(1.5, 5.0, 0.0)).to_array(),
        Vec3::NEG_Y.to_array(),
    )
    .unwrap();
    let dragged_3d = drag_handle_3d(&picked_3d, &drag_ray).unwrap();
    assert_eq!(dragged_3d.path, "Radius");
    assert!(matches!(dragged_3d.value, EditedZoneProperty::Float(r) if (r - 3.5).abs() < 0.05));

    let blend_ray = Ray3D::new(
        (blend_h.position + blend_h.axis * 0.5 + Vec3::Z * 5.0).to_array(),
        Vec3::NEG_Z.to_array(),
    )
    .unwrap();
    let dragged_blend = drag_handle_3d(blend_h, &blend_ray).unwrap();
    assert_eq!(dragged_blend.path, "BlendDistance");
    assert!(matches!(dragged_blend.value, EditedZoneProperty::Float(b) if b > 1.0));
}
