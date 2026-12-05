use acacia_app::App;
use acacia_core::{BodyType, Entity, PhysicsEventPhase};
use acacia_node::{NodeComponentRegistry, NodeDimension, NodePlugin, load_node, save_node, to_toml_string};
use glam::{BVec3, Quat, Vec3};
use uuid::Uuid;

use super::PhysicsPlugin3D;
use crate::backend::RapierBackend3D;
use acacia_ecs::{DEFAULT_FIXED_DELTA_SECS, FixedTimestep, GlobalTransform3D, LocalTransform3D};
use acacia_physics3d::{
    CharacterController3D, Collider3D, ColliderProps3D, CollisionEvent3D, DebugDrawBuffer3D, ForceBuffer3D,
    PhysicsConfig3D, PhysicsDebugConfig3D, PhysicsWorld3D, Rigidbody3D,
};

mod enablement;
mod forces;
mod publish_events;
mod writeback;

fn make_app() -> App {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(PhysicsPlugin3D);
    app
}

fn make_transform(pos: Vec3) -> LocalTransform3D {
    LocalTransform3D {
        position: pos,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    }
}

fn make_global_transform(pos: Vec3) -> GlobalTransform3D {
    GlobalTransform3D {
        position: pos,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    }
}

/// An app that runs one fixed tick per update.
fn ticking_app() -> App {
    let mut app = make_app();
    app.add_resource(FixedTimestep {
        fixed_delta_secs: DEFAULT_FIXED_DELTA_SECS,
        delta_secs: DEFAULT_FIXED_DELTA_SECS,
        max_iterations: 1,
        ..FixedTimestep::new()
    });
    app
}

fn spawn_body(app: &mut App, position: Vec3) -> Entity {
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        Rigidbody3D {
            gravity_scale: 0.0,
            ..Rigidbody3D::default()
        },
    );
    app.world.add_component(entity, Collider3D::sphere(0.5));
    app.world.add_component(entity, make_transform(position));
    app.world.add_component(entity, make_global_transform(position));
    entity
}

#[test]
fn plugin_registers_resources() {
    let app = make_app();

    assert!(app.world.get_resource::<PhysicsWorld3D>().is_some());
    assert!(app.world.get_resource::<PhysicsConfig3D>().is_some());
    assert!(app.world.get_resource::<ForceBuffer3D>().is_some());
    assert!(app.world.get_resource::<DebugDrawBuffer3D>().is_some());
    assert!(app.world.get_resource::<PhysicsDebugConfig3D>().is_some());
}

#[test]
fn plugin_without_node_preserves_registration_for_later_node_plugin() {
    let mut app = App::new();
    app.add_plugin(PhysicsPlugin3D);
    app.add_plugin(NodePlugin);

    assert!(app.world.get_resource::<PhysicsWorld3D>().is_some());
    assert!(app.world.get_resource::<PhysicsConfig3D>().is_some());
    assert!(
        app.world
            .resource::<NodeComponentRegistry>()
            .get_by_name("Rigidbody3D")
            .is_some()
    );
}

#[test]
fn node_component_registration_creates_missing_registry() {
    let mut app = App::new();
    PhysicsPlugin3D::try_register_node_components(&mut app).expect("missing node registry should be created");
    assert!(
        app.world
            .resource::<NodeComponentRegistry>()
            .get_by_name("Collider3D")
            .is_some()
    );
}

#[test]
fn plugin_node_components_save_and_load_with_stable_fields() {
    let mut app = make_app();

    let entity = app.world.spawn();
    app.world.assign_id(entity);
    app.world.add_component(entity, NodeDimension::D3);
    app.world.add_component(entity, LocalTransform3D::identity());
    app.world.add_component(entity, Collider3D::capsule(0.5, 0.25));
    app.world.add_component(
        entity,
        ColliderProps3D {
            filter: acacia_ecs::CollisionFilter::default(),
            offset: Vec3::new(1.0, 2.0, 3.0),
            is_trigger: true,
            density: 2.5,
            contact_skin: 0.01,
            ..ColliderProps3D::default()
        },
    );
    app.world.add_component(
        entity,
        Rigidbody3D {
            body_type: BodyType::Kinematic,
            gravity_scale: 0.5,
            linear_damping: 0.1,
            angular_damping: 0.2,
            freeze_rotation: BVec3::new(true, false, true),
            freeze_position: BVec3::new(false, true, false),
            ccd_enabled: true,
            mass_override: Some(12.0),
        },
    );
    app.world.add_component(
        entity,
        CharacterController3D {
            skin_width: 0.05,
            step_height: 0.4,
            max_iterations: 8,
            ..CharacterController3D::default()
        },
    );

    let registry = app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let node_file = save_node(&app.world, &registry, Uuid::new_v4(), "PhysicsNode", &[entity])
        .expect("physics components should save");
    let toml = to_toml_string(&node_file).expect("node file should serialize");

    let mut loaded_app = make_app();
    let loaded_registry = loaded_app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let load = load_node(&mut loaded_app.world, &loaded_registry, &toml).expect("physics components should load");
    let loaded = load.root_entities[0];

    assert_eq!(
        *loaded_app.world.get_component::<Collider3D>(loaded).unwrap(),
        Collider3D::capsule(0.5, 0.25)
    );
    let props = loaded_app
        .world
        .get_component::<ColliderProps3D>(loaded)
        .expect("collider props should load");
    assert_eq!(props.offset, Vec3::new(1.0, 2.0, 3.0));
    assert!(props.is_trigger);
    assert_eq!(props.density, 2.5);
    let body = loaded_app
        .world
        .get_component::<Rigidbody3D>(loaded)
        .expect("rigidbody should load");
    assert_eq!(body.body_type, BodyType::Kinematic);
    assert_eq!(body.freeze_rotation, BVec3::new(true, false, true));
    assert_eq!(body.mass_override, Some(12.0));
    let controller = loaded_app
        .world
        .get_component::<CharacterController3D>(loaded)
        .expect("character controller should load");
    assert_eq!(controller.skin_width, 0.05);
    assert_eq!(controller.step_height, 0.4);
    assert_eq!(controller.max_iterations, 8);
    assert!(!controller.is_grounded);
}

#[test]
fn gravity_pulls_dynamic_body_down() {
    let mut app = make_app();

    let entity = app.world.spawn();
    app.world.insert(entity, Rigidbody3D::default());
    app.world.insert(entity, Collider3D::sphere(0.5));
    app.world.insert(entity, make_transform(Vec3::new(0.0, 10.0, 0.0)));
    app.world
        .insert(entity, make_global_transform(Vec3::new(0.0, 10.0, 0.0)));

    for _ in 0..10 {
        app.update();
    }

    let transform = app.world.get::<LocalTransform3D>(entity).unwrap();
    assert!(
        transform.position.y < 10.0,
        "Body should fall under gravity, y was {}",
        transform.position.y
    );
}

#[test]
fn writeback_under_transform_only_parent_keeps_global_world_space() {
    let mut app = make_app();

    let parent = app.world.spawn();
    app.world.insert(parent, make_transform(Vec3::new(5.0, 0.0, 0.0)));
    app.world
        .insert(parent, make_global_transform(Vec3::new(5.0, 0.0, 0.0)));

    let child = app.world.spawn();
    app.world.insert(child, Rigidbody3D::default());
    app.world.insert(child, Collider3D::sphere(0.5));
    app.world.insert(child, make_transform(Vec3::ZERO));
    app.world
        .insert(child, make_global_transform(Vec3::new(0.0, 10.0, 0.0)));
    app.world.set_parent(child, parent);

    for _ in 0..5 {
        app.update();
    }

    let cg = app
        .world
        .get::<GlobalTransform3D>(child)
        .map(|transform| *transform)
        .unwrap();
    let cl = app
        .world
        .get::<LocalTransform3D>(child)
        .map(|transform| *transform)
        .unwrap();
    let pg = app
        .world
        .get::<GlobalTransform3D>(parent)
        .map(|transform| *transform)
        .unwrap();
    let body_pos = {
        let physics_world = app.world.resource::<PhysicsWorld3D>();
        physics_world.body_pose(child).unwrap().0
    };

    assert!(
        (cg.position - body_pos).length() < 1e-4,
        "global should stay at the rapier body pose. global={:?} body={:?}",
        cg.position,
        body_pos
    );
    assert!(
        ((pg.position + cl.position) - cg.position).length() < 1e-4,
        "local should be parent-relative. parent={:?} local={:?} global={:?}",
        pg.position,
        cl.position,
        cg.position
    );
    assert!(cg.position.y < 10.0, "child should have fallen");
}

#[test]
fn static_body_does_not_move() {
    let mut app = make_app();

    let entity = app.world.spawn();
    app.world.insert(
        entity,
        Rigidbody3D {
            body_type: BodyType::Static,
            ..Rigidbody3D::default()
        },
    );
    app.world.insert(entity, Collider3D::sphere(0.5));
    app.world.insert(entity, make_transform(Vec3::new(0.0, 5.0, 0.0)));
    app.world
        .insert(entity, make_global_transform(Vec3::new(0.0, 5.0, 0.0)));

    for _ in 0..10 {
        app.update();
    }

    let transform = app.world.get::<LocalTransform3D>(entity).unwrap();
    assert!(
        (transform.position.y - 5.0).abs() < 1e-4,
        "Static body should not move, y was {}",
        transform.position.y
    );
}

#[test]
fn kinematic_body_not_affected_by_gravity() {
    let mut app = make_app();

    let entity = app.world.spawn();
    app.world.insert(
        entity,
        Rigidbody3D {
            body_type: BodyType::Kinematic,
            ..Rigidbody3D::default()
        },
    );
    app.world.insert(entity, make_transform(Vec3::new(0.0, 5.0, 0.0)));
    app.world
        .insert(entity, make_global_transform(Vec3::new(0.0, 5.0, 0.0)));

    for _ in 0..10 {
        app.update();
    }

    let transform = app.world.get::<LocalTransform3D>(entity).unwrap();
    assert!(
        (transform.position.y - 5.0).abs() < 1e-4,
        "Kinematic body should not be pulled by gravity, y was {}",
        transform.position.y
    );
}

#[test]
fn collider_shape_change_detected_at_runtime() {
    let mut app = make_app();

    let entity = app.world.spawn();
    app.world.insert(entity, Rigidbody3D::default());
    app.world.insert(entity, Collider3D::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    app.world.insert(entity, make_transform(Vec3::ZERO));
    app.world.insert(entity, make_global_transform(Vec3::ZERO));

    // Run a few frames so the body and collider are created in Rapier.
    for _ in 0..2 {
        app.update();
    }

    // Verify the initial collider is a cuboid.
    {
        let pw = app.world.resource::<PhysicsWorld3D>();
        let backend = pw
            .backend_as_any()
            .downcast_ref::<RapierBackend3D>()
            .expect("rapier backend");
        let ch = backend.lookup_collider(entity).expect("collider should exist");
        let col = backend.core.collider_set.get(ch).expect("rapier collider present");
        assert!(col.shape().as_cuboid().is_some(), "initial shape should be a cuboid");
    }

    // Change the collider to a sphere at runtime.
    app.world.insert(entity, Collider3D::sphere(2.0));

    // Run another frame to trigger change detection.
    app.update();

    // Verify the Rapier collider is now a ball.
    {
        let pw = app.world.resource::<PhysicsWorld3D>();
        let backend = pw
            .backend_as_any()
            .downcast_ref::<RapierBackend3D>()
            .expect("rapier backend");
        let ch = backend.lookup_collider(entity).expect("collider should exist");
        let col = backend.core.collider_set.get(ch).expect("rapier collider present");
        assert!(col.shape().as_ball().is_some(), "shape should have changed to a sphere");
        let radius = col.shape().as_ball().unwrap().radius;
        assert!(
            (radius - 2.0).abs() < 1e-5,
            "sphere radius should be 2.0, got {}",
            radius
        );
    }
}

#[test]
fn force_via_buffer_moves_body() {
    let mut app = make_app();

    let entity = app.world.spawn();
    app.world.insert(
        entity,
        Rigidbody3D {
            gravity_scale: 0.0,
            ..Rigidbody3D::default()
        },
    );
    app.world.insert(entity, Collider3D::sphere(0.5));
    app.world.insert(entity, make_transform(Vec3::ZERO));
    app.world.insert(entity, make_global_transform(Vec3::ZERO));

    {
        let buffer = app.world.resource_mut::<ForceBuffer3D>();
        buffer.add_force(entity, Vec3::new(1000.0, 0.0, 0.0));
    }

    for _ in 0..5 {
        app.update();
    }

    let transform = app.world.get::<LocalTransform3D>(entity).unwrap();
    assert!(
        transform.position.x > 0.0,
        "Body should move in +X due to force, x was {}",
        transform.position.x
    );
}

#[test]
fn fixed_update_uses_the_authoritative_clock_for_one_second() {
    let mut app = make_app();
    app.add_resource(FixedTimestep {
        fixed_delta_secs: DEFAULT_FIXED_DELTA_SECS,
        delta_secs: DEFAULT_FIXED_DELTA_SECS,
        max_iterations: 1,
        ..FixedTimestep::new()
    });
    app.world.resource_mut::<PhysicsConfig3D>().fixed_timestep = 1.0 / 120.0;

    let entity = app.world.spawn();
    app.world.insert(
        entity,
        Rigidbody3D {
            gravity_scale: 0.0,
            ..Rigidbody3D::default()
        },
    );
    app.world.insert(entity, Collider3D::sphere(0.5));
    app.world.insert(entity, make_transform(Vec3::ZERO));
    app.world.insert(entity, make_global_transform(Vec3::ZERO));

    app.update();
    app.world.resource_mut::<PhysicsWorld3D>().set_velocity(entity, Vec3::X);

    for _ in 0..60 {
        app.update();
    }

    let physics_world = app.world.resource::<PhysicsWorld3D>();
    let simulated_x = physics_world
        .body_pose(entity)
        .expect("body should remain in the physics world")
        .0
        .x;
    assert!(
        (simulated_x - 1.0).abs() < 1e-3,
        "60 canonical ticks should simulate one second, got x={simulated_x}"
    );
    assert_eq!(
        physics_world
            .backend_as_any()
            .downcast_ref::<RapierBackend3D>()
            .expect("rapier backend")
            .core
            .integration_parameters
            .dt,
        DEFAULT_FIXED_DELTA_SECS
    );
}

fn set_filter_3d(app: &mut App, entity: acacia_core::Entity, membership: u32, mask: u32) {
    let mut props = app
        .world
        .get_component::<ColliderProps3D>(entity)
        .map(|props| *props)
        .unwrap_or_default();
    props.filter = acacia_ecs::CollisionFilter { membership, mask };
    app.world.insert(entity, props);
}
fn spawn_filtered_body_3d(app: &mut App, pos: Vec3, membership: u32, mask: u32) -> acacia_core::Entity {
    let e = app.world.spawn();
    app.world.insert(
        e,
        Rigidbody3D {
            gravity_scale: 0.0,
            ..Default::default()
        },
    );
    app.world.insert(e, Collider3D::sphere(0.5));
    set_filter_3d(app, e, membership, mask);
    app.world.insert(e, make_transform(pos));
    app.world.insert(e, make_global_transform(pos));
    e
}
fn pair_in_contact_3d(app: &App, a: acacia_core::Entity, b: acacia_core::Entity) -> bool {
    app.world.read_events::<CollisionEvent3D>().is_some_and(|events| {
        events
            .iter()
            .any(|ev| (ev.entity_a == a && ev.entity_b == b) || (ev.entity_a == b && ev.entity_b == a))
    })
}

#[test]
fn collision_requires_both_masks_and_updates_at_runtime() {
    let mut app = make_app();
    let a = spawn_filtered_body_3d(&mut app, Vec3::ZERO, 2, 4);
    let b = spawn_filtered_body_3d(&mut app, Vec3::new(0.1, 0.0, 0.0), 4, 0);
    for _ in 0..5 {
        app.update();
        assert!(!pair_in_contact_3d(&app, a, b));
    }
    set_filter_3d(&mut app, b, 4, 2);
    let mut contacted = false;
    for _ in 0..10 {
        app.update();
        contacted |= pair_in_contact_3d(&app, a, b);
    }
    assert!(
        contacted,
        "editing a live collider filter must enable its permitted pair"
    );
}
#[test]
fn zero_membership_never_contacts() {
    let mut app = make_app();
    let a = spawn_filtered_body_3d(&mut app, Vec3::ZERO, 0, u32::MAX);
    let b = spawn_filtered_body_3d(&mut app, Vec3::new(0.1, 0.0, 0.0), 4, u32::MAX);
    for _ in 0..10 {
        app.update();
        assert!(!pair_in_contact_3d(&app, a, b));
    }
}

#[test]
fn buffered_force_at_point_acts_for_one_step() {
    let mut app = make_app();
    app.add_resource(FixedTimestep {
        fixed_delta_secs: DEFAULT_FIXED_DELTA_SECS,
        delta_secs: DEFAULT_FIXED_DELTA_SECS,
        max_iterations: 1,
        ..FixedTimestep::new()
    });
    let entity = app.world.spawn();
    app.world.insert(
        entity,
        Rigidbody3D {
            gravity_scale: 0.0,
            linear_damping: 0.0,
            angular_damping: 0.0,
            ..Rigidbody3D::default()
        },
    );
    app.world.insert(entity, Collider3D::cuboid(Vec3::splat(0.5)));
    app.world.insert(entity, make_transform(Vec3::ZERO));
    app.world.insert(entity, make_global_transform(Vec3::ZERO));
    app.update();
    app.world
        .resource_mut::<ForceBuffer3D>()
        .add_force_at_point(entity, Vec3::Y * 60.0, Vec3::X);
    app.update();
    let velocities = |app: &App| {
        let physics = app.world.resource::<PhysicsWorld3D>();
        (
            physics.get_velocity(entity).unwrap(),
            physics.get_angular_velocity(entity).unwrap(),
        )
    };
    let first = velocities(&app);
    assert!(first.0.length() > 0.001);
    assert!(first.1.length() > 0.001);
    app.update();
    let second = velocities(&app);
    assert!(
        (second.0 - first.0).length() < 1.0e-4,
        "force persisted: {first:?} -> {second:?}"
    );
    assert!(
        (second.1 - first.1).length() < 1.0e-4,
        "torque persisted: {first:?} -> {second:?}"
    );
}

#[test]
fn inspection_provider_captures_3d_active_sleeping_colliders_joints_and_step_stats() {
    use acacia_inspection::{InspectionRegistry, InspectionRequest, PlaySessionId};
    use acacia_physics_core::inspection::{PHYSICS_INSPECTION_DOMAIN, decode_physics_inspection};
    use acacia_physics3d::{Joint3D, JointType3D};

    let mut app = ticking_app();
    let a = spawn_body(&mut app, Vec3::ZERO);
    let b = spawn_body(&mut app, Vec3::new(3.0, 0.0, 0.0));
    let joint = app.world.spawn();
    app.world.insert(
        joint,
        Joint3D {
            body_a: a,
            body_b: b,
            joint_type: JointType3D::Fixed,
            anchor_a: Vec3::ZERO,
            anchor_b: Vec3::ZERO,
            break_force: None,
            break_torque: None,
            enable_collision: false,
            broken: false,
        },
    );

    app.update();
    app.world.resource_mut::<PhysicsWorld3D>().sleep(b);

    let registry = InspectionRegistry::from_world(&app.world);
    let session = PlaySessionId::fresh();
    let reply = registry
        .answer_capture(
            Some(session),
            1,
            InspectionRequest {
                session,
                domain: PHYSICS_INSPECTION_DOMAIN.to_owned(),
                query: Vec::new(),
            },
            &app.world,
        )
        .expect("expected capture reply");
    let snapshot = decode_physics_inspection(&reply.records[0].payload).expect("decode physics inspection");
    let dim3 = snapshot.dim3.expect("dim3 snapshot");
    assert_eq!(dim3.dimension, 3);
    assert_eq!(dim3.total_bodies, 2);
    assert_eq!(dim3.sleeping_bodies, 1);
    assert_eq!(dim3.active_bodies, 1);
    assert_eq!(dim3.colliders, 2);
    assert_eq!(dim3.joints, 1);
    assert!(dim3.step.steps >= 1);
    assert_eq!(dim3.worlds.len(), 1);
}
