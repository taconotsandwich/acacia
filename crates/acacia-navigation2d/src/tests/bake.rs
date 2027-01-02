use acacia_core::engine::{ToScript, script_slice};
use std::sync::Arc;

use super::*;
use crate::query::NavMeshQuery2D;
use crate::source::SourceOutline;
use acacia_navigation::raycast::NavRaycastReason;

fn rectangle(min: Vec2, max: Vec2) -> Vec<Vec2> {
    vec![min, Vec2::new(max.x, min.y), max, Vec2::new(min.x, max.y)]
}

fn agent(radius: f32) -> AgentType {
    AgentType {
        radius,
        ..AgentType::default()
    }
}

fn room() -> NavMeshBuilder2D {
    let mut builder = NavMeshBuilder2D::new();
    builder.add_outline(
        script_slice(&rectangle(Vec2::ZERO, Vec2::splat(10.0))),
        NavAreaId::WALKABLE,
    );
    builder
}

#[test]
fn concave_room_bakes_a_complete_path_around_its_corner() {
    let mut builder = NavMeshBuilder2D::new();
    builder.add_outline(
        &[
            Vector2::ZERO,
            Vector2::new(6.0, 0.0),
            Vector2::new(6.0, 2.0),
            Vector2::splat(2.0),
            Vector2::new(2.0, 6.0),
            Vector2::new(0.0, 6.0),
        ],
        NavAreaId::WALKABLE,
    );
    let mesh = builder.bake(&agent(0.0), &NavMeshBakeSettings2D::default()).unwrap();
    assert!(mesh.locate(Vec2::splat(5.0)).is_none());
    let query = NavMeshQuery2D::new(Arc::new(mesh));
    let path = query.find_path(Vec2::new(5.0, 1.0), Vec2::new(1.0, 5.0));
    assert!(path.is_complete());
    assert!(path.waypoints().len() >= 3);
}

#[test]
fn holes_are_cut_and_both_boundaries_erode_by_the_agent_radius() {
    let mut builder = room();
    builder.add_outline(
        script_slice(&rectangle(Vec2::splat(4.0), Vec2::splat(6.0))),
        NavAreaId::NOT_WALKABLE,
    );
    let mesh = builder.bake(&agent(0.5), &NavMeshBakeSettings2D::default()).unwrap();
    assert_eq!(mesh.bounds(), (Vec2::splat(0.5), Vec2::splat(9.5)));
    assert!(mesh.locate(Vec2::new(0.25, 2.0)).is_none());
    assert!(mesh.locate(Vec2::new(3.75, 5.0)).is_none());
    assert!(mesh.locate(Vec2::splat(5.0)).is_none());
    let query = NavMeshQuery2D::new(Arc::new(mesh));
    assert!(query.find_path(Vec2::new(2.0, 5.0), Vec2::new(8.0, 5.0)).is_complete());
    let ray = query
        .raycast(Vec2::new(2.0, 5.0), Vec2::new(8.0, 5.0))
        .expect("the hole stops the ray");
    assert_eq!(ray.reason, NavRaycastReason::Edge);
    assert_eq!(ray.point, Vector2::new(3.5, 5.0));
    assert_eq!(ray.distance, 1.5);
    assert_eq!(ray.normal, Vector2::UNIT_X);
}

#[test]
fn higher_area_wins_and_t_junctions_stay_connected_with_vertex_caps() {
    let mut builder = room();
    builder.add_outline(
        script_slice(&rectangle(Vec2::new(3.0, 0.0), Vec2::new(7.0, 10.0))),
        NavAreaId::JUMP,
    );
    builder.add_outline(
        script_slice(&rectangle(Vec2::new(5.0, 4.0), Vec2::new(10.0, 6.0))),
        NavAreaId::new(4).unwrap(),
    );
    for max_verts_per_poly in [3, 4, 6, 255] {
        let mesh = builder
            .bake(&agent(0.0), &NavMeshBakeSettings2D { max_verts_per_poly })
            .unwrap();
        assert!(
            mesh.polygons()
                .iter()
                .all(|poly| poly.vertex_indices.len() <= usize::from(max_verts_per_poly))
        );
        let overlap = mesh.locate(Vec2::new(6.0, 5.0)).unwrap();
        assert_eq!(mesh.polygons()[overlap as usize].area, 4);
        let low = mesh.locate(Vec2::new(4.0, 5.0)).unwrap();
        assert_eq!(mesh.polygons()[low as usize].area, 2);
        let query = NavMeshQuery2D::new(Arc::new(mesh));
        assert!(query.find_path(Vec2::ONE, Vec2::splat(9.0)).is_complete());
        assert!(query.is_reachable(Vec2::ONE, Vec2::splat(9.0)));
    }
}

#[test]
fn obstacle_shapes_and_open_edges_cut_walkable_geometry() {
    let mut builder = room();
    builder.add_obstacle_circle(Vector2::splat(2.0), 0.5);
    builder.add_obstacle_box(Vector2::splat(5.0), Vector2::new(1.0, 0.25), 0.5);
    builder.add_obstacle_polygon(script_slice(&rectangle(Vec2::new(7.0, 1.0), Vec2::new(8.0, 2.0))));
    builder.add_obstacle_polyline(&[Vector2::new(7.0, 4.0), Vector2::new(7.0, 8.0)]);
    let mesh = builder.bake(&agent(0.25), &NavMeshBakeSettings2D::default()).unwrap();
    for point in [
        Vec2::splat(2.0),
        Vec2::splat(5.0),
        Vec2::new(7.5, 1.5),
        Vec2::new(7.0, 6.0),
    ] {
        assert!(mesh.locate(point).is_none(), "obstacle at {point}");
    }
    assert!(mesh.locate(Vec2::new(1.0, 8.0)).is_some());
}

#[test]
fn open_edges_remain_barriers_for_point_agents() {
    let mut builder = room();
    builder.add_obstacle_polyline(&[Vector2::new(5.0, 0.0), Vector2::new(5.0, 10.0)]);
    let mesh = builder.bake(&agent(0.0), &NavMeshBakeSettings2D::default()).unwrap();
    assert!(mesh.locate(Vec2::splat(5.0)).is_none());
    let query = NavMeshQuery2D::new(Arc::new(mesh));
    assert!(!query.is_reachable(Vec2::new(2.0, 5.0), Vec2::new(8.0, 5.0)));
    let ray = query.raycast(Vec2::new(2.0, 5.0), Vec2::new(8.0, 5.0));
    assert_eq!(ray.expect("the wall stops the ray").reason, NavRaycastReason::Edge);
}

#[test]
fn source_transform_applies_to_outlines_and_obstructions() {
    let source = NavMeshSource2D {
        outlines: vec![SourceOutline {
            points: rectangle(Vec2::ZERO, Vec2::splat(4.0)),
            area: acacia_navigation::area::NavAreaId::JUMP,
        }],
        obstructions: vec![rectangle(Vec2::ONE, Vec2::splat(2.0))],
    };
    let mut builder = NavMeshBuilder2D::new();
    builder.add_source(
        &source,
        Affine2::from_scale_angle_translation(Vec2::new(-2.0, 1.0), 0.0, Vec2::new(10.0, 3.0)),
    );
    let mesh = builder.bake(&agent(0.0), &NavMeshBakeSettings2D::default()).unwrap();
    assert_eq!(mesh.bounds(), (Vec2::new(2.0, 3.0), Vec2::new(10.0, 7.0)));
    assert!(mesh.locate(Vec2::new(7.0, 4.5)).is_none());
    assert!(mesh.polygons().iter().all(|poly| poly.area == 2));
}

#[test]
fn overlapping_outlines_and_duplicate_obstructions_are_deterministic() {
    let mut builder = room();
    builder.add_outline(
        script_slice(&rectangle(Vec2::new(5.0, 0.0), Vec2::new(15.0, 10.0))),
        NavAreaId::WALKABLE,
    );
    for _ in 0..2 {
        builder.add_obstacle_box(Vector2::splat(5.0), Vector2::ONE, 0.0);
    }
    let first = builder.bake(&agent(0.0), &NavMeshBakeSettings2D::default()).unwrap();
    for _ in 0..8 {
        let mesh = builder.bake(&agent(0.0), &NavMeshBakeSettings2D::default()).unwrap();
        assert_eq!(mesh.vertices(), first.vertices());
        assert_eq!(mesh.polygons(), first.polygons());
    }
    assert_eq!(first.bounds().1, Vec2::new(15.0, 10.0));
}

#[test]
fn empty_eroded_and_subgrid_regions_report_no_walkable_area() {
    let mut builder = NavMeshBuilder2D::new();
    assert_eq!(
        builder
            .bake(&agent(0.0), &NavMeshBakeSettings2D::default())
            .unwrap_err(),
        BakeError2D::NoWalkableArea
    );
    builder.add_outline(
        script_slice(&rectangle(Vec2::ZERO, Vec2::new(0.00001, 1.0))),
        NavAreaId::WALKABLE,
    );
    assert_eq!(
        builder
            .bake(&agent(0.0), &NavMeshBakeSettings2D::default())
            .unwrap_err(),
        BakeError2D::NoWalkableArea
    );
    assert_eq!(
        room().bake(&agent(6.0), &NavMeshBakeSettings2D::default()).unwrap_err(),
        BakeError2D::NoWalkableArea
    );
    let mut builder = room();
    builder.clear();
    assert_eq!(
        builder
            .bake(&agent(0.0), &NavMeshBakeSettings2D::default())
            .unwrap_err(),
        BakeError2D::NoWalkableArea
    );
}

#[test]
fn invalid_settings_and_polygons_are_rejected() {
    assert!(matches!(
        room().bake(&agent(-1.0), &NavMeshBakeSettings2D::default()),
        Err(BakeError2D::InvalidSettings(_))
    ));
    assert!(matches!(
        room().bake(&agent(0.0), &NavMeshBakeSettings2D { max_verts_per_poly: 2 }),
        Err(BakeError2D::InvalidSettings(_))
    ));
    for points in [
        vec![Vec2::NAN, Vec2::X, Vec2::Y],
        vec![Vec2::ZERO, Vec2::ONE, Vec2::X, Vec2::Y],
    ] {
        let mut builder = room();
        builder.add_outline(script_slice(&points), NavAreaId::WALKABLE);
        assert_eq!(
            builder
                .bake(&agent(0.0), &NavMeshBakeSettings2D::default())
                .unwrap_err(),
            BakeError2D::InvalidPolygon { index: 1 }
        );
    }
}

#[test]
fn polyline_obstacles_14x14_grid_bake_into_valid_navmesh() {
    let cells = 14_usize;
    let cell = 10.0_f32;
    let size = cells as f32 * cell;
    let mut builder = NavMeshBuilder2D::new();
    builder.add_outline(
        script_slice(&rectangle(Vec2::ZERO, Vec2::splat(size))),
        NavAreaId::WALKABLE,
    );
    for row in (0..cells).step_by(5) {
        let bottom = (row as f32 * cell - 1.0).max(0.0);
        builder.add_outline(
            script_slice(&rectangle(Vec2::new(0.0, bottom), Vec2::new(size, bottom + 2.0))),
            NavAreaId::new(3).unwrap(),
        );
    }
    let mut centers = Vec::with_capacity(cells * cells);
    for index in 0..cells * cells {
        let middle = (Vec2::new((index % cells) as f32, (index / cells) as f32) + 0.5) * cell;
        let at = middle + Vec2::from_angle(index as f32 * 0.9) * ((index % 7) as f32 / 7.0);
        let dir = Vec2::from_angle((index % 11) as f32 * 0.3) * 2.0;
        builder.add_obstacle_polyline(&[(at - dir).to_script(), (at + dir).to_script()]);
        centers.push(at);
    }
    let mesh = builder
        .bake(&AgentType::default(), &NavMeshBakeSettings2D::default())
        .expect("14x14 grid of polyline obstacles should bake");
    assert!(mesh.polygons().len() > cells * cells);
    for center in centers {
        assert!(
            mesh.locate(center).is_none(),
            "polyline obstacle at {center} was not cut"
        );
    }
    let query = NavMeshQuery2D::new(Arc::new(mesh));
    assert!(query.find_path(Vec2::splat(1.0), Vec2::splat(size - 1.0)).is_complete());
}
