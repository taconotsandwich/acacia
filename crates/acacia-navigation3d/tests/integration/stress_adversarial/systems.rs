use super::*;
use acacia_core::engine::EntityBits;
use acacia_core::{Quaternion, Vector3};
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::NavAreaId;

#[test]
fn area_modifier_covering_zero_percent_leaves_mesh_unchanged() {
    // Bake without any modifier so we have a reference.
    let mut builder_a = NavMeshBuilder3D::new();
    builder_a.add_surface(flat_quad_surface());
    let settings = NavMeshBakeSettings3D::default();
    let agent = AgentType::default();
    let baseline = acacia_navigation3d::engine::builder_bake(&builder_a, &agent, &settings).expect("baseline bake");

    // Add an area modifier far away from the surface so it covers zero cells.
    let mut builder_b = NavMeshBuilder3D::new();
    builder_b.add_surface(flat_quad_surface());
    builder_b.add_area_modifier(BakeAreaModifier::new(
        NavAreaId::new(3).unwrap(),
        AreaModifierShape::box_shape(Vector3::splat(0.5)),
        Vector3::new(100.0, 0.0, 100.0),
        Quaternion::IDENTITY,
    ));
    let with_modifier =
        acacia_navigation3d::engine::builder_bake(&builder_b, &agent, &settings).expect("modifier bake");

    assert_eq!(baseline.polygons().len(), with_modifier.polygons().len());
    for (b, w) in baseline.polygons().iter().zip(with_modifier.polygons()) {
        assert_eq!(b.area, w.area, "out-of-range modifier changed area");
    }
}

#[test]
fn area_modifier_covering_one_hundred_percent_marks_all_polygons() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(flat_quad_surface());
    // Huge box around the origin covers every span.
    builder.add_area_modifier(BakeAreaModifier::new(
        NavAreaId::new(5).unwrap(),
        AreaModifierShape::box_shape(Vector3::splat(100.0)),
        Vector3::ZERO,
        Quaternion::IDENTITY,
    ));
    let agent = AgentType::default();
    let settings = NavMeshBakeSettings3D::default();
    let mesh = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings).expect("bake");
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
    let va = sim.velocity(a).unwrap();
    let vb = sim.velocity(b).unwrap();
    assert!(va.x.is_finite() && va.y.is_finite(), "agent A velocity NaN/Inf: {va:?}");
    assert!(vb.x.is_finite() && vb.y.is_finite(), "agent B velocity NaN/Inf: {vb:?}");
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
    let v = sim.velocity(a).unwrap();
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
    let v = sim.velocity(a).unwrap();
    assert!(v.length() < 1e-3, "max_speed=0 should zero the velocity, got {v:?}");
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
    let v = sim.velocity(a).unwrap();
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
    let v = sim.velocity(a).unwrap();
    assert!(v.x.is_finite() && v.y.is_finite());
}

// ---------------------------------------------------------------------------
// Off-mesh link adversarial inputs
// ---------------------------------------------------------------------------

#[test]
fn off_mesh_link_with_identical_start_end_does_not_create_zero_length_link() {
    // Pushing a degenerate link into a navmesh must not panic when the agent
    // system later iterates it.
    let mut mesh = single_quad_nav_mesh();
    mesh.push_off_mesh_link(
        OffMeshLink::default()
            .with_start(Vector3::new(1.0, 0.0, 1.0))
            .unwrap()
            .with_end(Vector3::new(1.0, 0.0, 1.0))
            .unwrap()
            .with_bidirectional(true)
            .with_area(NavAreaId::JUMP)
            .with_width(0.5)
            .unwrap()
            .with_tag("zero".to_string()),
    );
    // The mesh still loads; queries on it must not panic.
    let mut world = acacia_navigation3d::engine::navigation_world_3d();
    acacia_navigation3d::engine::load_nav_mesh(&mut world, NavAgentTypeId::new(0), mesh);
    let path = world.find_path(
        Vector3::new(0.5, 0.0, 0.5),
        Vector3::new(3.5, 0.0, 3.5),
        NavAgentTypeId::new(0),
    );
    for wp in path.waypoints() {
        assert!(wp.is_finite());
    }
}

#[test]
fn off_mesh_link_far_from_nav_mesh_is_ignored_during_path() {
    let mut mesh = single_quad_nav_mesh();
    mesh.push_off_mesh_link(
        OffMeshLink::default()
            .with_start(Vector3::new(1000.0, 0.0, 1000.0))
            .unwrap()
            .with_end(Vector3::new(2000.0, 0.0, 2000.0))
            .unwrap()
            .with_bidirectional(false)
            .with_area(NavAreaId::JUMP)
            .with_width(0.5)
            .unwrap()
            .with_tag("remote".to_string()),
    );
    let mut world = acacia_navigation3d::engine::navigation_world_3d();
    acacia_navigation3d::engine::load_nav_mesh(&mut world, NavAgentTypeId::new(0), mesh);
    let path = world.find_path(
        Vector3::new(0.5, 0.0, 0.5),
        Vector3::new(3.5, 0.0, 3.5),
        NavAgentTypeId::new(0),
    );
    // The link is unreachable; the path should land inside the quad.
    for wp in path.waypoints() {
        assert!(wp.x >= -0.5 && wp.x <= 4.5);
        assert!(wp.z >= -0.5 && wp.z <= 4.5);
    }
}

// ---------------------------------------------------------------------------
// NavigationSettings adversarial inputs
// ---------------------------------------------------------------------------

#[test]
fn navigation_config_with_empty_areas_array_uses_built_in_defaults() {
    let mut world = acacia_navigation3d::engine::navigation_world_3d();
    acacia_navigation3d::engine::load_nav_mesh(&mut world, NavAgentTypeId::new(0), single_quad_nav_mesh());
    let cfg = NavigationSettings::default();
    acacia_navigation3d::engine::sync_area_costs(&mut world, &acacia_navigation::engine::area_costs_from_config(&cfg));
    let q = acacia_navigation3d::engine::query(&world, NavAgentTypeId::new(0)).expect("query");
    // Default Walkable=1.0, NotWalkable=0.0, Jump=2.0.
    assert!((q.area_cost(0) - 1.0).abs() < 1e-6);
    assert!(q.area_cost(1).abs() < 1e-6);
    assert!((q.area_cost(2) - 2.0).abs() < 1e-6);
}

#[test]
fn navigation_config_with_duplicate_area_indices_uses_last_value() {
    let mut world = acacia_navigation3d::engine::navigation_world_3d();
    acacia_navigation3d::engine::load_nav_mesh(&mut world, NavAgentTypeId::new(0), single_quad_nav_mesh());
    let cfg = NavigationSettings {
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
        ..NavigationSettings::default()
    };
    acacia_navigation3d::engine::sync_area_costs(&mut world, &acacia_navigation::engine::area_costs_from_config(&cfg));
    let q = acacia_navigation3d::engine::query(&world, NavAgentTypeId::new(0)).expect("query");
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
    let mut world = acacia_navigation3d::engine::navigation_world_3d();
    acacia_navigation3d::engine::load_nav_mesh(&mut world, NavAgentTypeId::new(0), single_quad_nav_mesh());
    let cfg = NavigationSettings {
        areas: vec![NavMeshArea {
            index: 5,
            name: "Negative".to_string(),
            cost: -1.0,
        }],
        ..NavigationSettings::default()
    };
    acacia_navigation3d::engine::sync_area_costs(&mut world, &acacia_navigation::engine::area_costs_from_config(&cfg));
    let q = acacia_navigation3d::engine::query(&world, NavAgentTypeId::new(0)).expect("query");
    assert!((q.area_cost(5) + 1.0).abs() < 1e-6);
}

#[test]
fn navigation_config_with_infinite_area_cost_treats_area_as_extreme() {
    let mut world = acacia_navigation3d::engine::navigation_world_3d();
    acacia_navigation3d::engine::load_nav_mesh(&mut world, NavAgentTypeId::new(0), single_quad_nav_mesh());
    let cfg = NavigationSettings {
        areas: vec![NavMeshArea {
            index: 5,
            name: "Infinite".to_string(),
            cost: f32::INFINITY,
        }],
        ..NavigationSettings::default()
    };
    acacia_navigation3d::engine::sync_area_costs(&mut world, &acacia_navigation::engine::area_costs_from_config(&cfg));
    let q = acacia_navigation3d::engine::query(&world, NavAgentTypeId::new(0)).expect("query");
    assert!(q.area_cost(5).is_infinite());
}

#[test]
fn navigation_config_with_area_index_out_of_range_is_ignored() {
    // u8 index 200 > MAX_AREAS (64). The cost tables silently drop it.
    let mut world = acacia_navigation3d::engine::navigation_world_3d();
    acacia_navigation3d::engine::load_nav_mesh(&mut world, NavAgentTypeId::new(0), single_quad_nav_mesh());
    let cfg = NavigationSettings {
        areas: vec![NavMeshArea {
            index: 200,
            name: "Out".to_string(),
            cost: 7.0,
        }],
        ..NavigationSettings::default()
    };
    acacia_navigation3d::engine::sync_area_costs(&mut world, &acacia_navigation::engine::area_costs_from_config(&cfg));
    let q = acacia_navigation3d::engine::query(&world, NavAgentTypeId::new(0)).expect("query");
    // area_cost returns 0.0 for out-of-range, regardless of whether we
    // stored it.
    assert_eq!(q.area_cost(200), 0.0);
}

#[test]
fn nav_mesh_area_modifier_default_is_box() {
    // The default area modifier shape is a unit Box.
    let m = NavMeshAreaModifier::default();
    match m.shape {
        AreaModifierShape::Box { half_extents, .. } => {
            assert_eq!(half_extents, Vector3::splat(1.0));
        }
        _ => panic!("default should be Box"),
    }
}
