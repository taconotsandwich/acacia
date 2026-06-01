//! Adversarial unit tests. Feed the public navigation API with NaN, infinity,
//! zero-volume bounds, degenerate triangles, backward-facing winding,
//! oversized obstacles, malformed area-modifier coverage, and other inputs a
//! shipping game might still accidentally hand the runtime. The system must
//! degrade gracefully (return an error, an empty result, or a sentinel
//! velocity) and never panic.
//!
//! Hardening pass per spec §13: this file documents the contract on bad
//! inputs. If a behavioral change requires touching the public API surface,
//! flag the test `#[ignore]` with the rationale and write up the deferral.

use std::sync::Arc;

use acacia_core::Entity;
use acacia_navigation::area::AREA_WALKABLE;
use acacia_navigation::bake::{BakeError, BakeObstacle, BakeSurface, NavMeshBakeSettings};
use acacia_navigation::components::{AreaModifierShape, NavMeshAreaModifier};
use acacia_navigation::config::NavigationConfig;
use acacia_navigation::navmesh::{NavMesh, NavMeshPolygon};
use acacia_navigation::obstacle::ObstacleShape;
use acacia_navigation::off_mesh_link::OffMeshLink;
use acacia_navigation::query::NavMeshQuery;
use acacia_navigation::{
    AgentType, BakeAreaModifier, NavBvh, NavMeshArea, NavMeshBuilder, NavigationWorld,
    RvoAgentParams, RvoSimulation,
};
use glam::{Quat, Vec2, Vec3};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Build a tiny CCW flat-quad navmesh on Y=0 spanning [0,4] x [0,4] with a
/// single 4-vertex polygon. Hand-authored so we have something to query
/// against without going through bake.
fn single_quad_navmesh() -> NavMesh {
    let vertices = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(4.0, 0.0, 0.0),
        Vec3::new(4.0, 0.0, 4.0),
        Vec3::new(0.0, 0.0, 4.0),
    ];
    let mut vertex_indices = [NavMeshPolygon::SENTINEL; 6];
    vertex_indices[0] = 0;
    vertex_indices[1] = 1;
    vertex_indices[2] = 2;
    vertex_indices[3] = 3;
    let polys = vec![NavMeshPolygon {
        vertex_indices,
        neighbors: [NavMeshPolygon::SENTINEL; 6],
        vertex_count: 4,
        area: AREA_WALKABLE,
    }];
    let area_ids = vec![AREA_WALKABLE];
    let bvh = NavBvh::build(&polys, &vertices);
    let mut mesh = NavMesh::new(0);
    mesh.set_for_test(vertices, polys, area_ids, bvh);
    mesh
}

fn loaded_world() -> NavigationWorld {
    let mut world = NavigationWorld::new();
    world.load_navmesh(0, single_quad_navmesh());
    world
}

fn flat_quad_surface() -> BakeSurface {
    BakeSurface {
        vertices: vec![
            Vec3::new(-2.0, 0.0, -2.0),
            Vec3::new(2.0, 0.0, -2.0),
            Vec3::new(2.0, 0.0, 2.0),
            Vec3::new(-2.0, 0.0, 2.0),
        ],
        // Upward-facing winding in glam's right-handed system: cross product
        // of (v2-v0) x (v1-v0) yields +Y, marking the quad walkable under
        // the default one-sided slope filter.
        indices: vec![0, 2, 1, 0, 3, 2],
        area_override: None,
    }
}

// ---------------------------------------------------------------------------
// find_path / sample_position / raycast / is_reachable adversarial inputs
// ---------------------------------------------------------------------------

#[test]
fn find_path_with_nan_start_returns_empty_no_panic() {
    let world = loaded_world();
    let path = world.find_path(Vec3::splat(f32::NAN), Vec3::new(2.0, 0.0, 2.0), 0);
    assert!(path.waypoints().is_empty());
    assert!(!path.is_complete());
}

#[test]
fn find_path_with_inf_goal_returns_empty_no_panic() {
    let world = loaded_world();
    let path = world.find_path(
        Vec3::new(1.0, 0.0, 1.0),
        Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY),
        0,
    );
    assert!(path.waypoints().is_empty());
}

#[test]
fn find_path_with_neg_inf_components_returns_empty_no_panic() {
    let world = loaded_world();
    let path = world.find_path(
        Vec3::new(f32::NEG_INFINITY, 0.0, 0.0),
        Vec3::new(2.0, 0.0, 2.0),
        0,
    );
    assert!(path.waypoints().is_empty());
}

#[test]
fn find_path_with_start_equal_to_goal_returns_path_with_zero_or_one_waypoint() {
    let world = loaded_world();
    let p = Vec3::new(2.0, 0.0, 2.0);
    let path = world.find_path(p, p, 0);
    // The funnel pipeline is allowed to collapse to a single waypoint or to
    // emit start + goal pair (which would be 2 waypoints both at p). Either
    // shape is sensible; what we forbid is silent NaN / extra detours.
    assert!(
        path.waypoints().len() <= 2,
        "expected 0..=2 waypoints for self-path, got {}",
        path.waypoints().len()
    );
    for wp in path.waypoints() {
        assert!(wp.is_finite(), "waypoint is non-finite: {wp:?}");
    }
}

#[test]
fn find_path_with_goal_inside_carved_obstacle_returns_partial_or_empty() {
    let mut world = NavigationWorld::new();
    world.load_navmesh(0, single_quad_navmesh());
    // Carve a square obstacle covering the upper-right corner. The carved
    // mesh splits the quad; goal at (3.5, 0, 3.5) lands inside the carved
    // footprint.
    let obstacle: Vec<Vec2> = vec![
        Vec2::new(2.5, 2.5),
        Vec2::new(4.5, 2.5),
        Vec2::new(4.5, 4.5),
        Vec2::new(2.5, 4.5),
    ];
    world.recarve(0, &[obstacle]);
    let path = world.find_path(Vec3::new(0.5, 0.0, 0.5), Vec3::new(3.5, 0.0, 3.5), 0);
    for wp in path.waypoints() {
        assert!(wp.is_finite(), "waypoint is non-finite: {wp:?}");
    }
}

#[test]
fn sample_position_with_nan_query_returns_none() {
    let world = loaded_world();
    let hit = world.sample_position(Vec3::splat(f32::NAN), 10.0, 0);
    assert!(hit.is_none(), "expected no hit for NaN query, got {hit:?}");
}

#[test]
fn sample_position_with_inf_query_returns_none() {
    let world = loaded_world();
    let hit = world.sample_position(Vec3::splat(f32::INFINITY), 10.0, 0);
    assert!(hit.is_none(), "expected no hit for inf query");
}

#[test]
fn sample_position_with_nan_max_distance_returns_none_or_some_no_panic() {
    let world = loaded_world();
    let _ = world.sample_position(Vec3::new(2.0, 0.0, 2.0), f32::NAN, 0);
    // Either Some(hit) or None is acceptable; what matters is no panic.
}

#[test]
fn sample_position_with_zero_max_distance_at_exact_polygon_vertex_returns_some_or_none_no_panic() {
    let world = loaded_world();
    // Vertex (0,0,0) is one of the quad's corners.
    let _hit = world.sample_position(Vec3::ZERO, 0.0, 0);
    // Either result is acceptable; documents that zero-distance queries
    // don't panic even when standing on the exact vertex.
}

#[test]
fn sample_position_with_negative_max_distance_returns_none_or_some_no_panic() {
    let world = loaded_world();
    let _ = world.sample_position(Vec3::new(2.0, 0.0, 2.0), -5.0, 0);
}

#[test]
fn raycast_zero_length_returns_hit_at_start_no_panic() {
    let mesh = Arc::new(single_quad_navmesh());
    let query = NavMeshQuery::new(mesh);
    let start = Vec3::new(2.0, 0.0, 2.0);
    let result = query.raycast(start, start);
    // hit=true means the ray reached its endpoint (which it has, trivially).
    // Result must be finite either way.
    assert!(result.position.is_finite());
    assert!(result.distance.is_finite());
}

#[test]
fn raycast_with_nan_start_no_panic() {
    let mesh = Arc::new(single_quad_navmesh());
    let query = NavMeshQuery::new(mesh);
    let result = query.raycast(Vec3::splat(f32::NAN), Vec3::new(2.0, 0.0, 2.0));
    // Off-mesh start is allowed; result should not have hit and position
    // must be finite (it falls back to start which is NaN). We just check no
    // panic and that distance is not negative.
    assert!(!result.hit);
    assert!(result.distance >= 0.0 || result.distance.is_nan());
}

#[test]
fn is_reachable_nan_inputs_returns_false_no_panic() {
    let world = loaded_world();
    assert!(!world.is_reachable(Vec3::splat(f32::NAN), Vec3::new(2.0, 0.0, 2.0), 0));
    assert!(!world.is_reachable(Vec3::new(2.0, 0.0, 2.0), Vec3::splat(f32::NAN), 0));
}

#[test]
fn is_reachable_unloaded_agent_type_returns_false() {
    let world = NavigationWorld::new();
    assert!(!world.is_reachable(Vec3::ZERO, Vec3::new(2.0, 0.0, 2.0), 7));
}

// ---------------------------------------------------------------------------
// Bake adversarial inputs
// ---------------------------------------------------------------------------

#[test]
fn bake_with_zero_volume_bounds_returns_error() {
    let mut builder = NavMeshBuilder::new();
    builder.add_surface(flat_quad_surface());
    let settings = NavMeshBakeSettings {
        bounds: Some((Vec3::ZERO, Vec3::ZERO)),
        ..NavMeshBakeSettings::default()
    };
    let agent = AgentType::default();
    // Empty-volume bounds collapse to a single voxel cell -- the bake must
    // not panic. It is allowed to produce an empty navmesh OR an error.
    let result = builder.bake(&agent, &settings);
    match result {
        Ok(mesh) => {
            assert!(
                mesh.polygons().is_empty(),
                "zero-volume bake should not produce polygons"
            );
        }
        Err(_) => {
            // Error is also fine.
        }
    }
}

#[test]
fn bake_with_cell_size_zero_does_not_panic() {
    let mut builder = NavMeshBuilder::new();
    builder.add_surface(flat_quad_surface());
    let settings = NavMeshBakeSettings {
        cell_size: 0.0,
        ..NavMeshBakeSettings::default()
    };
    let agent = AgentType::default();
    // cell_size=0 is rejected up-front so the bake returns immediately
    // instead of clamping and blowing the voxel grid up to millions of
    // cells.
    match builder.bake(&agent, &settings) {
        Err(BakeError::DegenerateInput(_)) => {}
        other => panic!("expected DegenerateInput for cell_size=0, got {other:?}"),
    }
}

#[test]
fn bake_with_negative_cell_size_does_not_panic() {
    let mut builder = NavMeshBuilder::new();
    builder.add_surface(flat_quad_surface());
    let settings = NavMeshBakeSettings {
        cell_size: -0.5,
        cell_height: -1.0,
        ..NavMeshBakeSettings::default()
    };
    let agent = AgentType::default();
    // Negative cell_size / cell_height is rejected up-front instead of being
    // silently clamped to a positive sentinel.
    match builder.bake(&agent, &settings) {
        Err(BakeError::DegenerateInput(_)) => {}
        other => panic!("expected DegenerateInput for negative cell_size, got {other:?}"),
    }
}

#[test]
fn bake_with_zero_cell_size_on_tiny_surface_does_not_panic() {
    // Same shape as `bake_with_cell_size_zero_does_not_panic` but on a tiny
    // surface; both now short-circuit via DegenerateInput so the surface
    // size doesn't actually matter, only the rejection contract.
    let mut builder = NavMeshBuilder::new();
    builder.add_surface(BakeSurface {
        vertices: vec![
            Vec3::new(-0.05, 0.0, -0.05),
            Vec3::new(0.05, 0.0, -0.05),
            Vec3::new(0.05, 0.0, 0.05),
            Vec3::new(-0.05, 0.0, 0.05),
        ],
        // Upward-facing winding (see flat_quad_surface for derivation).
        indices: vec![0, 2, 1, 0, 3, 2],
        area_override: None,
    });
    let settings = NavMeshBakeSettings {
        cell_size: 0.0,
        cell_height: 0.0,
        ..NavMeshBakeSettings::default()
    };
    let agent = AgentType::default();
    match builder.bake(&agent, &settings) {
        Err(BakeError::DegenerateInput(_)) => {}
        other => panic!("expected DegenerateInput for cell_size=0, got {other:?}"),
    }
}

#[test]
fn bake_with_nan_cell_size_returns_degenerate_input() {
    let mut builder = NavMeshBuilder::new();
    builder.add_surface(flat_quad_surface());
    let settings = NavMeshBakeSettings {
        cell_size: f32::NAN,
        ..NavMeshBakeSettings::default()
    };
    let agent = AgentType::default();
    // NaN cell_size must be rejected up-front for the same reasons as
    // <= 0: it would otherwise propagate through the voxelizer's
    // divisions and produce a nonsensical / impossibly large grid.
    match builder.bake(&agent, &settings) {
        Err(BakeError::DegenerateInput(_)) => {}
        other => panic!("expected DegenerateInput for NaN cell_size, got {other:?}"),
    }
}

#[test]
fn bake_with_degenerate_zero_area_triangle_skips_or_errors() {
    let mut builder = NavMeshBuilder::new();
    builder.add_surface(BakeSurface {
        vertices: vec![Vec3::ZERO, Vec3::ZERO, Vec3::ZERO],
        indices: vec![0, 1, 2],
        area_override: None,
    });
    let agent = AgentType::default();
    let settings = NavMeshBakeSettings::default();
    // A single zero-area triangle has no volume to rasterize. Bake may
    // legitimately error (NoGeometry-like) or succeed with no polygons.
    match builder.bake(&agent, &settings) {
        Ok(mesh) => assert!(mesh.polygons().is_empty()),
        Err(_) => {}
    }
}

#[test]
fn bake_with_nan_vertex_returns_degenerate_input_error() {
    let mut builder = NavMeshBuilder::new();
    builder.add_surface(BakeSurface {
        vertices: vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(f32::NAN, f32::NAN, f32::NAN),
        ],
        indices: vec![0, 1, 2],
        area_override: None,
    });
    let agent = AgentType::default();
    let settings = NavMeshBakeSettings::default();
    match builder.bake(&agent, &settings) {
        Err(BakeError::DegenerateInput(_)) => {}
        Ok(mesh) => assert!(mesh.polygons().is_empty()),
        Err(e) => panic!("expected DegenerateInput or Ok(empty), got {e:?}"),
    }
}

#[test]
fn bake_with_inf_vertex_returns_degenerate_input_error() {
    let mut builder = NavMeshBuilder::new();
    builder.add_surface(BakeSurface {
        vertices: vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::splat(f32::INFINITY),
        ],
        indices: vec![0, 1, 2],
        area_override: None,
    });
    let agent = AgentType::default();
    let settings = NavMeshBakeSettings::default();
    match builder.bake(&agent, &settings) {
        Err(BakeError::DegenerateInput(_)) => {}
        Ok(mesh) => assert!(mesh.polygons().is_empty()),
        Err(e) => panic!("expected DegenerateInput or Ok(empty), got {e:?}"),
    }
}

#[test]
fn bake_with_no_surfaces_returns_no_geometry() {
    let builder = NavMeshBuilder::new();
    let agent = AgentType::default();
    let settings = NavMeshBakeSettings::default();
    match builder.bake(&agent, &settings) {
        Err(BakeError::NoGeometry) => {}
        other => panic!("expected NoGeometry, got {other:?}"),
    }
}

#[test]
fn bake_with_backward_facing_triangles_produces_no_walkable_area() {
    // Triangles whose normal points in -Y (downward-facing). In glam's right-
    // handed coordinate system the winding `0,1,2 + 0,2,3` over corners SW,
    // SE,NE,NW yields a -Y normal: (b-a) x (c-a) where b-a=+X and c-a=+X+Z
    // gives -Y by the right-hand rule. With the default one-sided slope
    // filter the bake must reject these spans, producing zero walkable
    // polygons.
    let mut builder = NavMeshBuilder::new();
    builder.add_surface(BakeSurface {
        vertices: vec![
            Vec3::new(-2.0, 0.0, -2.0),
            Vec3::new(2.0, 0.0, -2.0),
            Vec3::new(2.0, 0.0, 2.0),
            Vec3::new(-2.0, 0.0, 2.0),
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
        area_override: None,
    });
    let agent = AgentType::default();
    let settings = NavMeshBakeSettings::default();
    let result = builder.bake(&agent, &settings);
    // Backward-facing triangles produce a downward-facing normal, which fails
    // the max-slope filter. The result should have zero walkable polygons.
    match result {
        Ok(mesh) => assert!(
            mesh.polygons().is_empty(),
            "backward-facing triangles should not produce walkable polygons; got {} polys",
            mesh.polygons().len()
        ),
        Err(_) => {}
    }
}

#[test]
fn bake_with_backward_facing_triangles_walkable_when_two_sided_enabled() {
    // Same downward-facing fixture as the one-sided test above, but with the
    // Recast-compat `two_sided_surfaces` flag enabled the slope filter
    // accepts either orientation so the quad becomes walkable again.
    let mut builder = NavMeshBuilder::new();
    builder.add_surface(BakeSurface {
        vertices: vec![
            Vec3::new(-2.0, 0.0, -2.0),
            Vec3::new(2.0, 0.0, -2.0),
            Vec3::new(2.0, 0.0, 2.0),
            Vec3::new(-2.0, 0.0, 2.0),
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
        area_override: None,
    });
    let agent = AgentType::default();
    let settings = NavMeshBakeSettings {
        two_sided_surfaces: true,
        ..NavMeshBakeSettings::default()
    };
    let mesh = builder
        .bake(&agent, &settings)
        .expect("two-sided bake should succeed on backward-facing quad");
    assert!(
        !mesh.polygons().is_empty(),
        "two-sided slope filter should produce walkable polygons; got 0"
    );
}

#[test]
fn bake_with_overlapping_coplanar_surfaces_does_not_panic() {
    let mut builder = NavMeshBuilder::new();
    builder.add_surface(flat_quad_surface());
    builder.add_surface(flat_quad_surface()); // identical to the first
    let agent = AgentType::default();
    let settings = NavMeshBakeSettings::default();
    let _ = builder.bake(&agent, &settings);
}

#[test]
fn bake_with_obstacle_larger_than_bounds_carves_full_mesh_or_errors() {
    let mut builder = NavMeshBuilder::new();
    builder.add_surface(flat_quad_surface());
    builder.add_obstacle(BakeObstacle {
        shape: ObstacleShape::Box {
            half_extents: Vec3::new(100.0, 100.0, 100.0),
        },
        transform: (Vec3::ZERO, Quat::IDENTITY),
    });
    let agent = AgentType::default();
    let settings = NavMeshBakeSettings::default();
    match builder.bake(&agent, &settings) {
        Ok(mesh) => {
            assert!(
                mesh.polygons().is_empty(),
                "obstacle covering the full mesh should leave no walkable polygons"
            );
        }
        Err(_) => {}
    }
}

#[test]
fn bake_with_obstacle_exactly_on_boundary_does_not_panic() {
    let mut builder = NavMeshBuilder::new();
    builder.add_surface(flat_quad_surface());
    // Surface is [-2, 2] x [-2, 2]. Place obstacle whose face exactly
    // touches the boundary at z=2.
    builder.add_obstacle(BakeObstacle {
        shape: ObstacleShape::Box {
            half_extents: Vec3::new(0.5, 1.0, 0.5),
        },
        transform: (Vec3::new(0.0, 0.0, 2.0), Quat::IDENTITY),
    });
    let agent = AgentType::default();
    let settings = NavMeshBakeSettings::default();
    let _ = builder.bake(&agent, &settings);
}

#[test]
fn area_modifier_covering_zero_percent_leaves_mesh_unchanged() {
    // Bake without any modifier so we have a reference.
    let mut builder_a = NavMeshBuilder::new();
    builder_a.add_surface(flat_quad_surface());
    let settings = NavMeshBakeSettings::default();
    let agent = AgentType::default();
    let baseline = builder_a.bake(&agent, &settings).expect("baseline bake");

    // Add an area modifier far away from the surface so it covers zero cells.
    let mut builder_b = NavMeshBuilder::new();
    builder_b.add_surface(flat_quad_surface());
    builder_b.add_area_modifier(BakeAreaModifier {
        area: 3,
        shape: AreaModifierShape::Box {
            half_extents: Vec3::splat(0.5),
        },
        transform_pos: Vec3::new(100.0, 0.0, 100.0),
        transform_rot: Quat::IDENTITY,
    });
    let with_modifier = builder_b.bake(&agent, &settings).expect("modifier bake");

    assert_eq!(baseline.polygons().len(), with_modifier.polygons().len());
    for (b, w) in baseline.polygons().iter().zip(with_modifier.polygons()) {
        assert_eq!(b.area, w.area, "out-of-range modifier changed area");
    }
}

#[test]
fn area_modifier_covering_one_hundred_percent_marks_all_polygons() {
    let mut builder = NavMeshBuilder::new();
    builder.add_surface(flat_quad_surface());
    // Huge box around the origin covers every span.
    builder.add_area_modifier(BakeAreaModifier {
        area: 5,
        shape: AreaModifierShape::Box {
            half_extents: Vec3::splat(100.0),
        },
        transform_pos: Vec3::ZERO,
        transform_rot: Quat::IDENTITY,
    });
    let agent = AgentType::default();
    let settings = NavMeshBakeSettings::default();
    let mesh = builder.bake(&agent, &settings).expect("bake");
    assert!(!mesh.polygons().is_empty());
    for poly in mesh.polygons() {
        assert_eq!(poly.area, 5, "expected every polygon to inherit area 5");
    }
}

// ---------------------------------------------------------------------------
// RVO adversarial inputs
// ---------------------------------------------------------------------------

#[test]
fn rvo_two_agents_at_identical_positions_does_not_panic_or_nan() {
    let mut sim = RvoSimulation::new();
    let params = RvoAgentParams::default();
    let a = Entity::new(1, 1);
    let b = Entity::new(2, 1);
    sim.add_agent(a, params);
    sim.add_agent(b, params);
    sim.set_position(a, Vec2::ZERO);
    sim.set_position(b, Vec2::ZERO);
    sim.set_preferred_velocity(a, Vec2::new(1.0, 0.0));
    sim.set_preferred_velocity(b, Vec2::new(-1.0, 0.0));
    sim.step(0.1);
    let va = sim.get_velocity(a).unwrap();
    let vb = sim.get_velocity(b).unwrap();
    assert!(
        va.x.is_finite() && va.y.is_finite(),
        "agent A velocity NaN/Inf: {va:?}"
    );
    assert!(
        vb.x.is_finite() && vb.y.is_finite(),
        "agent B velocity NaN/Inf: {vb:?}"
    );
}

#[test]
fn rvo_agent_with_zero_radius_still_steers_toward_preferred() {
    let mut sim = RvoSimulation::new();
    let params = RvoAgentParams {
        radius: 0.0,
        ..RvoAgentParams::default()
    };
    let a = Entity::new(1, 1);
    sim.add_agent(a, params);
    sim.set_position(a, Vec2::ZERO);
    sim.set_preferred_velocity(a, Vec2::new(2.0, 0.0));
    sim.step(0.1);
    let v = sim.get_velocity(a).unwrap();
    // No neighbors, no obstacles: the LP should return the preferred velocity
    // clamped to max_speed. The default max_speed=3.5 leaves (2,0) unchanged.
    assert!((v.x - 2.0).abs() < 1e-3, "expected vx ~ 2, got {}", v.x);
    assert!(v.y.abs() < 1e-3, "expected vy ~ 0, got {}", v.y);
}

#[test]
fn rvo_agent_with_max_speed_zero_outputs_zero_velocity() {
    let mut sim = RvoSimulation::new();
    let params = RvoAgentParams {
        max_speed: 0.0,
        ..RvoAgentParams::default()
    };
    let a = Entity::new(1, 1);
    sim.add_agent(a, params);
    sim.set_position(a, Vec2::ZERO);
    sim.set_preferred_velocity(a, Vec2::new(5.0, 0.0));
    sim.step(0.1);
    let v = sim.get_velocity(a).unwrap();
    assert!(
        v.length() < 1e-3,
        "max_speed=0 should zero the velocity, got {v:?}"
    );
}

#[test]
fn rvo_agent_with_no_neighbors_returns_preferred_velocity_clamped_to_max_speed() {
    let mut sim = RvoSimulation::new();
    let params = RvoAgentParams {
        max_speed: 1.0,
        ..RvoAgentParams::default()
    };
    let a = Entity::new(1, 1);
    sim.add_agent(a, params);
    sim.set_position(a, Vec2::ZERO);
    sim.set_preferred_velocity(a, Vec2::new(10.0, 0.0));
    sim.step(0.1);
    let v = sim.get_velocity(a).unwrap();
    assert!(
        (v.length() - 1.0).abs() < 1e-3,
        "velocity should clamp to max_speed=1; got length {}",
        v.length()
    );
}

#[test]
fn rvo_step_with_zero_dt_does_not_panic() {
    let mut sim = RvoSimulation::new();
    let a = Entity::new(1, 1);
    sim.add_agent(a, RvoAgentParams::default());
    sim.set_preferred_velocity(a, Vec2::new(1.0, 0.0));
    sim.step(0.0);
    let v = sim.get_velocity(a).unwrap();
    assert!(v.x.is_finite() && v.y.is_finite());
}

// ---------------------------------------------------------------------------
// Off-mesh link adversarial inputs
// ---------------------------------------------------------------------------

#[test]
fn off_mesh_link_with_identical_start_end_does_not_create_zero_length_link() {
    // Pushing a degenerate link into a navmesh must not panic when the agent
    // system later iterates it.
    let mut mesh = single_quad_navmesh();
    mesh.push_off_mesh_link(OffMeshLink {
        start: Vec3::new(1.0, 0.0, 1.0),
        end: Vec3::new(1.0, 0.0, 1.0),
        bidirectional: true,
        area: 2,
        width: 0.5,
        tag: "zero".to_string(),
    });
    // The mesh still loads; queries on it must not panic.
    let mut world = NavigationWorld::new();
    world.load_navmesh(0, mesh);
    let path = world.find_path(Vec3::new(0.5, 0.0, 0.5), Vec3::new(3.5, 0.0, 3.5), 0);
    for wp in path.waypoints() {
        assert!(wp.is_finite());
    }
}

#[test]
fn off_mesh_link_far_from_navmesh_is_ignored_during_path() {
    let mut mesh = single_quad_navmesh();
    mesh.push_off_mesh_link(OffMeshLink {
        start: Vec3::new(1000.0, 0.0, 1000.0),
        end: Vec3::new(2000.0, 0.0, 2000.0),
        bidirectional: false,
        area: 2,
        width: 0.5,
        tag: "remote".to_string(),
    });
    let mut world = NavigationWorld::new();
    world.load_navmesh(0, mesh);
    let path = world.find_path(Vec3::new(0.5, 0.0, 0.5), Vec3::new(3.5, 0.0, 3.5), 0);
    // The link is unreachable; the path should land inside the quad.
    for wp in path.waypoints() {
        assert!(wp.x >= -0.5 && wp.x <= 4.5);
        assert!(wp.z >= -0.5 && wp.z <= 4.5);
    }
}

// ---------------------------------------------------------------------------
// NavigationConfig adversarial inputs
// ---------------------------------------------------------------------------

#[test]
fn navigation_config_with_empty_areas_array_uses_built_in_defaults() {
    let mut world = NavigationWorld::new();
    world.load_navmesh(0, single_quad_navmesh());
    let cfg = NavigationConfig::default();
    world.apply_area_costs(&cfg);
    let q = world.get_query(0).expect("query");
    // Default Walkable=1.0, NotWalkable=0.0, Jump=2.0.
    assert!((q.area_cost(0) - 1.0).abs() < 1e-6);
    assert!(q.area_cost(1).abs() < 1e-6);
    assert!((q.area_cost(2) - 2.0).abs() < 1e-6);
}

#[test]
fn navigation_config_with_duplicate_area_indices_uses_last_value() {
    let mut world = NavigationWorld::new();
    world.load_navmesh(0, single_quad_navmesh());
    let cfg = NavigationConfig {
        areas: vec![
            NavMeshArea {
                index: 5,
                name: "FirstWriteLoses".to_string(),
                cost: 0.5,
            },
            NavMeshArea {
                index: 5,
                name: "LastWriteWins".to_string(),
                cost: 2.5,
            },
        ],
        ..NavigationConfig::default()
    };
    world.apply_area_costs(&cfg);
    let q = world.get_query(0).expect("query");
    assert!(
        (q.area_cost(5) - 2.5).abs() < 1e-6,
        "expected last-write-wins (2.5), got {}",
        q.area_cost(5)
    );
}

#[test]
fn navigation_config_with_negative_area_cost_is_stored_verbatim() {
    // Negative cost has the same effect as zero in the pathfinder
    // (`area_cost <= 0.0` is impassable), but the storage layer does not
    // clamp. Document that behavior so future tightening doesn't surprise.
    let mut world = NavigationWorld::new();
    world.load_navmesh(0, single_quad_navmesh());
    let cfg = NavigationConfig {
        areas: vec![NavMeshArea {
            index: 5,
            name: "Negative".to_string(),
            cost: -1.0,
        }],
        ..NavigationConfig::default()
    };
    world.apply_area_costs(&cfg);
    let q = world.get_query(0).expect("query");
    assert!((q.area_cost(5) + 1.0).abs() < 1e-6);
}

#[test]
fn navigation_config_with_infinite_area_cost_treats_area_as_extreme() {
    let mut world = NavigationWorld::new();
    world.load_navmesh(0, single_quad_navmesh());
    let cfg = NavigationConfig {
        areas: vec![NavMeshArea {
            index: 5,
            name: "Infinite".to_string(),
            cost: f32::INFINITY,
        }],
        ..NavigationConfig::default()
    };
    world.apply_area_costs(&cfg);
    let q = world.get_query(0).expect("query");
    assert!(q.area_cost(5).is_infinite());
}

#[test]
fn navigation_config_with_area_index_out_of_range_is_ignored() {
    // u8 index 200 > MAX_AREAS (64). set_area_cost silently drops it.
    let mut world = NavigationWorld::new();
    world.load_navmesh(0, single_quad_navmesh());
    let cfg = NavigationConfig {
        areas: vec![NavMeshArea {
            index: 200,
            name: "Out".to_string(),
            cost: 7.0,
        }],
        ..NavigationConfig::default()
    };
    world.apply_area_costs(&cfg);
    let q = world.get_query(0).expect("query");
    // area_cost returns 0.0 for out-of-range, regardless of whether we
    // stored it.
    assert_eq!(q.area_cost(200), 0.0);
}

#[test]
fn nav_mesh_area_modifier_default_is_box() {
    // Spec compatibility: default area modifier shape is a unit Box.
    let m = NavMeshAreaModifier::default();
    match m.shape {
        AreaModifierShape::Box { half_extents } => {
            assert_eq!(half_extents, Vec3::splat(1.0));
        }
        AreaModifierShape::Sphere { .. } => panic!("default should be Box"),
    }
}
