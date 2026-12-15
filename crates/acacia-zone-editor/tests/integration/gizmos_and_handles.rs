//! Tests covering all 5 `ZoneShape2D` & all 6 `ZoneShape3D` gizmos, exact parry-distance
//! falloff contours/hulls under non-uniform/mirrored transforms, drag handles, and shell tools.

use acacia_zone::{ZoneGeometry2D, ZoneGeometry3D, ZoneShape2D, ZoneShape3D};
use acacia_zone_editor::gizmos::geometry::{GizmoPrimitive, build_zone_2d_gizmos, build_zone_3d_gizmos};
use acacia_zone_editor::gizmos::handles::{
    EditedZoneProperty, ZoneHandleKind, build_handles_2d, build_handles_3d, drag_handle_2d, drag_handle_3d,
    pick_handle_2d, pick_handle_3d, picking_ray,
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
    let pick_ray = picking_ray(
        (radius_h.position + Vec3::new(0.0, 5.0, 0.0)).to_array(),
        Vec3::NEG_Y.to_array(),
    )
    .unwrap();
    let picked_3d = pick_handle_3d(&handles_3d, &pick_ray, Some(Vec3::new(0.0, 5.0, 0.0))).unwrap();
    assert_eq!(picked_3d.path, radius_h.path);

    let drag_ray = picking_ray(
        (radius_h.position + Vec3::new(1.5, 5.0, 0.0)).to_array(),
        Vec3::NEG_Y.to_array(),
    )
    .unwrap();
    let dragged_3d = drag_handle_3d(&picked_3d, &drag_ray).unwrap();
    assert_eq!(dragged_3d.path, "Radius");
    assert!(matches!(dragged_3d.value, EditedZoneProperty::Float(r) if (r - 3.5).abs() < 0.05));

    let blend_ray = picking_ray(
        (blend_h.position + blend_h.axis * 0.5 + Vec3::Z * 5.0).to_array(),
        Vec3::NEG_Z.to_array(),
    )
    .unwrap();
    let dragged_blend = drag_handle_3d(blend_h, &blend_ray).unwrap();
    assert_eq!(dragged_blend.path, "BlendDistance");
    assert!(matches!(dragged_blend.value, EditedZoneProperty::Float(b) if b > 1.0));
}

#[test]
fn gizmo_geometry_handles_and_hull_preserve_exact_extents_and_orientations() {
    use acacia_zone_editor::gizmos::geometry::HARD_EDGE_COLOR;

    let rect = ZoneShape2D::Rect {
        size: Vec2::new(6.0, 4.0),
    };
    let rect_center = Vec2::new(4.0, -2.5);
    let rect_zero = build_zone_2d_gizmos(&rect, rect_center, 0.0, Vec2::ONE, 0.0, 0.0).unwrap();
    let min_x = rect_zero
        .boundary_segments
        .iter()
        .flat_map(|(a, b)| [a.x, b.x])
        .reduce(f32::min)
        .unwrap();
    let max_x = rect_zero
        .boundary_segments
        .iter()
        .flat_map(|(a, b)| [a.x, b.x])
        .reduce(f32::max)
        .unwrap();
    assert!(
        (min_x - 1.0).abs() < 1e-3 && (max_x - 7.0).abs() < 1e-3,
        "{min_x}..{max_x}"
    );
    for prim in &rect_zero.primitives {
        if let GizmoPrimitive::Line { from, to, color, .. } = prim
            && *color == HARD_EDGE_COLOR
        {
            for p in [Vec2::new(from[0], from[1]), Vec2::new(to[0], to[1])] {
                assert!(
                    p.x >= 0.99 && p.x <= 7.01 && p.y >= -4.51 && p.y <= -0.49,
                    "zero-falloff tick point {p} left rect interior"
                );
            }
        }
    }

    let rect_falloff = build_zone_2d_gizmos(&rect, rect_center, 0.0, Vec2::ONE, 1.5, 0.0).unwrap();
    let falloff_max_y = rect_falloff
        .falloff_segments
        .iter()
        .flat_map(|(a, b)| [a.y, b.y])
        .reduce(f32::max)
        .unwrap();
    assert!((falloff_max_y - 1.0).abs() < 1e-3, "got {falloff_max_y}");
    for (a, b) in &rect_falloff.falloff_segments {
        for p in [a, b] {
            let rel = (*p - rect_center).abs();
            assert!(rel.x <= 4.55 && rel.y <= 3.55, "falloff arc escaped bounds: {p}");
        }
    }

    let cap_2d = ZoneShape2D::Capsule {
        radius: 1.0,
        half_height: 2.5,
    };
    let cap_2d_gizmo = build_zone_2d_gizmos(&cap_2d, Vec2::ZERO, 0.0, Vec2::ONE, 0.0, 0.0).unwrap();
    let cap_max_y = cap_2d_gizmo
        .boundary_segments
        .iter()
        .flat_map(|(a, b)| [a.y, b.y])
        .reduce(f32::max)
        .unwrap();
    assert!(cap_max_y > 3.4, "2D capsule top cap reached {cap_max_y}");

    let sphere_center = Vec3::new(-3.0, 5.0, 2.0);
    let sphere_gizmo = build_zone_3d_gizmos(
        &ZoneShape3D::Sphere { radius: 2.5 },
        sphere_center,
        Quat::IDENTITY,
        Vec3::ONE,
        1.0,
    )
    .unwrap();
    for (a, b) in &sphere_gizmo.boundary_segments {
        assert!((*a - *b).length() < 1.0, "sphere segment became a chord");
    }
    for (a, b) in &sphere_gizmo.falloff_segments {
        let ra = (*a - sphere_center).length();
        let rb = (*b - sphere_center).length();
        assert!((ra - 3.5).abs() < 1e-3 && (rb - 3.5).abs() < 1e-3, "{ra}, {rb}");
    }

    let box_shape = ZoneShape3D::Box {
        size: Vec3::new(6.0, 4.0, 8.0),
    };
    let box_gizmo = build_zone_3d_gizmos(&box_shape, Vec3::ZERO, Quat::IDENTITY, Vec3::ONE, 1.5).unwrap();
    let box_max_x = box_gizmo
        .falloff_segments
        .iter()
        .flat_map(|(a, b)| [a.x.abs(), b.x.abs()])
        .reduce(f32::max)
        .unwrap();
    assert!((box_max_x - 4.5).abs() < 1e-3, "box falloff x={box_max_x}");
    assert!(
        box_gizmo
            .falloff_segments
            .iter()
            .flat_map(|(a, b)| [a, b])
            .any(|p| p.z < -3.9 && p.x.abs() > 3.5),
        "expected corner arc on back -Z face"
    );

    let cap_3d = ZoneShape3D::Capsule {
        radius: 1.5,
        half_height: 3.0,
    };
    let cap_3d_gizmo = build_zone_3d_gizmos(&cap_3d, Vec3::ZERO, Quat::IDENTITY, Vec3::ONE, 0.0).unwrap();
    let cap3_max_y = cap_3d_gizmo
        .boundary_segments
        .iter()
        .flat_map(|(a, b)| [a.y, b.y])
        .reduce(f32::max)
        .unwrap();
    let cap3_min_y = cap_3d_gizmo
        .boundary_segments
        .iter()
        .flat_map(|(a, b)| [a.y, b.y])
        .reduce(f32::min)
        .unwrap();
    assert!(cap3_max_y > 4.4 && cap3_min_y < -4.4, "{cap3_min_y}..{cap3_max_y}");
    assert!(
        cap_3d_gizmo
            .boundary_segments
            .iter()
            .any(|(a, b)| (a.y + 3.0).abs() < 1e-3 && (b.y - 3.0).abs() < 1e-3),
        "expected vertical capsule rail"
    );

    let cyl = ZoneShape3D::Cylinder {
        radius: 2.0,
        half_height: 3.0,
    };
    let cyl_gizmo = build_zone_3d_gizmos(&cyl, Vec3::ZERO, Quat::IDENTITY, Vec3::ONE, 1.0).unwrap();
    let cyl_min_x = cyl_gizmo
        .falloff_segments
        .iter()
        .flat_map(|(a, b)| [a.x, b.x])
        .reduce(f32::min)
        .unwrap();
    assert!(cyl_min_x < -2.9, "cylinder falloff min_x={cyl_min_x}");
    assert!(
        cyl_gizmo
            .falloff_segments
            .iter()
            .any(|(a, b)| (a.y + 3.0).abs() < 1e-3 && (b.y - 3.0).abs() < 1e-3),
        "expected vertical cylinder falloff rail"
    );

    let rect_handles = build_handles_2d(
        &ZoneShape2D::Rect {
            size: Vec2::new(4.0, 2.0),
        },
        Vec2::ZERO,
        0.0,
        Vec2::ONE,
        0.5,
    );
    let blend_2d = rect_handles
        .iter()
        .find(|h| matches!(h.kind, ZoneHandleKind::BlendDistance))
        .unwrap();
    assert!((blend_2d.position.y - 1.5).abs() < 1e-3, "{}", blend_2d.position.y);

    let hull_handles = build_handles_3d(
        &ZoneShape3D::ConvexHull {
            points: vec![Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::Z],
        },
        Vec3::new(1.0, 2.0, 3.0),
        Quat::IDENTITY,
        Vec3::splat(2.0),
        0.5,
    );
    let hp = hull_handles
        .iter()
        .find(|h| matches!(h.kind, ZoneHandleKind::HullPoint(0)))
        .unwrap();
    assert!((hp.position - Vec3::new(3.0, 2.0, 3.0)).length() < 1e-4);

    let poly = ZoneShape2D::Polygon {
        points: vec![Vec2::new(1.0, 1.0), Vec2::new(-1.0, 0.0), Vec2::new(0.0, -1.0)],
    };
    let poly_handles = build_handles_2d(&poly, Vec2::ZERO, 0.0, Vec2::splat(2.0), 0.0);
    let pp = poly_handles
        .iter()
        .find(|h| matches!(h.kind, ZoneHandleKind::PolygonPoint(0)))
        .unwrap();
    let dragged_pp = drag_handle_2d(pp, Vec2::new(3.0, 1.0)).unwrap();
    assert!(
        matches!(
            dragged_pp.value,
            EditedZoneProperty::Vec2([x, y])
                if (x - 1.5).abs() < 1e-4 && (y - 0.5).abs() < 1e-4
        ),
        "{:?}",
        dragged_pp.value
    );

    let single_corner = marching_squares_2d(Vec2::ZERO, Vec2::ONE, 2, 2, 0.0, |p| {
        if p.x > 0.5 && p.y > 0.5 { 1.0 } else { -1.0 }
    });
    assert_eq!(single_corner.len(), 1);

    let shift = Vec3::new(10.0, 20.0, 30.0);
    let asym_oct = vec![
        shift + Vec3::X * 2.0,
        shift + Vec3::NEG_X * 1.3,
        shift + Vec3::Y * 3.0,
        shift + Vec3::NEG_Y * 2.2,
        shift + Vec3::Z * 1.5,
        shift + Vec3::NEG_Z * 1.1,
    ];
    assert_eq!(convex_hull_edges(&asym_oct).len(), 12);

    let shallow_wedge = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(-10.0, -0.3, 0.0),
        Vec3::new(0.0, -1.0, -1.0),
        Vec3::new(0.0, -1.0, 1.0),
        Vec3::new(10.0, -0.3, 0.0),
    ];
    assert_eq!(convex_hull_edges(&shallow_wedge).len(), 9);

    let rect_gizmo = build_zone_2d_gizmos(
        &ZoneShape2D::Rect {
            size: Vec2::new(6.0, 4.0),
        },
        Vec2::new(10.0, 20.0),
        0.0,
        Vec2::ONE,
        1.5,
        1.0,
    )
    .unwrap();
    assert!((rect_gizmo.boundary_segments[0].0 - Vec2::new(7.0, 18.0)).length() < 1e-4);
    assert!((rect_gizmo.boundary_segments[0].1 - Vec2::new(13.0, 18.0)).length() < 1e-4);
    assert!((rect_gizmo.falloff_segments[2].0 - Vec2::new(13.0, 23.5)).length() < 1e-4);
    assert!((rect_gizmo.falloff_segments[2].1 - Vec2::new(7.0, 23.5)).length() < 1e-4);
    let first_arc = rect_gizmo.falloff_segments[4];
    let arc_step = (first_arc.1 - first_arc.0).length();
    let expected_chord = 2.0 * 1.5 * (std::f32::consts::FRAC_PI_2 / 16.0).sin();
    assert!((arc_step - expected_chord).abs() < 1e-3, "got {arc_step}");

    let cap_2d = build_zone_2d_gizmos(
        &ZoneShape2D::Capsule {
            radius: 1.5,
            half_height: 2.5,
        },
        Vec2::ZERO,
        0.0,
        Vec2::ONE,
        0.0,
        1.0,
    )
    .unwrap();
    assert!(
        (cap_2d.boundary_segments[2].0 - Vec2::new(1.5, 2.5)).length() < 1e-4,
        "got {:?}",
        cap_2d.boundary_segments[2].0
    );

    let box_3d = build_zone_3d_gizmos(
        &ZoneShape3D::Box {
            size: Vec3::new(6.0, 4.0, 8.0),
        },
        Vec3::ZERO,
        Quat::IDENTITY,
        Vec3::ONE,
        1.5,
    )
    .unwrap();
    assert!((box_3d.falloff_segments[0].0.x - 4.5).abs() < 1e-4);
    assert!(
        box_3d.falloff_segments[24..]
            .iter()
            .any(|(a, _)| a.z < -3.9 && a.x.abs() > 4.4)
    );

    let cap_3d = build_zone_3d_gizmos(
        &ZoneShape3D::Capsule {
            radius: 1.5,
            half_height: 2.0,
        },
        Vec3::ZERO,
        Quat::IDENTITY,
        Vec3::ONE,
        0.0,
    )
    .unwrap();
    assert!(cap_3d.boundary_segments.iter().any(|(_, b)| b.y > 3.45));

    let cyl_3d = build_zone_3d_gizmos(
        &ZoneShape3D::Cylinder {
            radius: 2.0,
            half_height: 3.0,
        },
        Vec3::ZERO,
        Quat::IDENTITY,
        Vec3::ONE,
        1.5,
    )
    .unwrap();
    assert!(cyl_3d.falloff_segments[1].0.z.abs() > 0.5);
}
