use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_node::NodeComponentRegistry;

use crate::backend::RapierBackend3D;
use acacia_physics3d::resources::PhysicsParentTransformCache3D;
use acacia_physics3d::systems::{apply_collision_matrix, cache_parent_transforms};
use acacia_physics3d::{
    character_move, joint_break_check, joint_sync, physics_cleanup, physics_debug_draw,
    physics_step, physics_sync, physics_writeback, register_character_controller_descriptor,
    register_collider_descriptor, register_collider_props_descriptor,
    register_rigidbody_descriptor, CharacterController3D, CharacterMotionBuffer3D, Collider3D,
    ColliderProps3D, CollisionEvent3D, CollisionMatrix3D, DebugDrawBuffer3D, ForceBuffer3D,
    JointBrokenEvent3D, Physics3DConfig, PhysicsDebugConfig3D, PhysicsWorld3D, Rigidbody3D,
    TriggerEvent3D,
};

pub struct Physics3DPlugin;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Physics3DPluginError {
    MissingNodeComponentRegistry,
}

impl std::fmt::Display for Physics3DPluginError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingNodeComponentRegistry => f.write_str(
                "NodeComponentRegistry is missing; add NodePlugin before PhysicsPlugin to enable physics component serialization",
            ),
        }
    }
}

impl std::error::Error for Physics3DPluginError {}

impl Physics3DPlugin {
    pub fn try_register_node_components(app: &mut App) -> Result<(), Physics3DPluginError> {
        if app.world.get_resource::<NodeComponentRegistry>().is_none() {
            app.world.insert_resource(NodeComponentRegistry::new());
        }
        let registry = app
            .world
            .get_resource_mut::<NodeComponentRegistry>()
            .ok_or(Physics3DPluginError::MissingNodeComponentRegistry)?;
        register_collider_descriptor(registry);
        register_collider_props_descriptor(registry);
        register_rigidbody_descriptor(registry);
        register_character_controller_descriptor(registry);
        Ok(())
    }
}

impl Plugin for Physics3DPlugin {
    fn build(&self, app: &mut App) {
        // Idempotency guard. `App::add_plugin` does not deduplicate, and the
        // editor's play backend builds one app through two paths that both add
        // this plugin: `build_physics_app` (the base stack) and, when the
        // project manifest selects a physics package, `apply_engine_packages`.
        // A second `build` would push every physics system into its set again
        // and step the simulation twice per FixedUpdate tick (double gravity,
        // double forces). If `PhysicsWorld3D` is already present the plugin has
        // already run, so skip the duplicate registration.
        if app.world.get_resource::<PhysicsWorld3D>().is_some() {
            return;
        }

        app.world.register_component::<Collider3D>("Collider3D");
        app.world
            .register_component::<ColliderProps3D>("ColliderProps");
        app.world.register_component::<Rigidbody3D>("Rigidbody3D");
        app.world
            .register_component::<CharacterController3D>("CharacterController3D");

        if let Err(err) = Self::try_register_node_components(app) {
            tracing::warn!("{err}");
        }

        app.add_resource(PhysicsWorld3D::from_backend(Box::new(
            RapierBackend3D::new(),
        )));
        app.register_settings::<Physics3DConfig>();
        app.add_resource(ForceBuffer3D::new());
        app.add_resource(PhysicsParentTransformCache3D::default());
        app.add_resource(CharacterMotionBuffer3D::new());
        app.add_resource(CollisionMatrix3D::default());
        app.add_resource(DebugDrawBuffer3D::new());
        app.add_resource(PhysicsDebugConfig3D::default());

        app.add_event::<CollisionEvent3D>();
        app.add_event::<TriggerEvent3D>();
        app.add_event::<JointBrokenEvent3D>();

        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "PhysicsCleanup3D", physics_cleanup);
        // Apply the authored collision matrix into the runtime resource before
        // colliders are (re)built in PhysicsSync. PhysicsCleanup is ordered
        // before PhysicsSync, so this runs first.
        app.schedule.add_system_to_set(
            Phase::FixedUpdate,
            "PhysicsCleanup3D",
            apply_collision_matrix,
        );
        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "PhysicsSync3D", physics_sync);
        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "PhysicsSync3D", joint_sync);
        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "PhysicsStep3D", physics_step);
        app.schedule.add_system_to_set(
            Phase::FixedUpdate,
            "PhysicsJointBreak3D",
            joint_break_check,
        );
        app.schedule.add_system_to_set(
            Phase::FixedUpdate,
            "PhysicsParentTransformCache3D",
            cache_parent_transforms,
        );
        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "PhysicsWriteback3D", physics_writeback);

        app.schedule
            .add_system_to_set(Phase::Update, "CharacterMove", character_move);

        app.schedule
            .add_system_to_set(Phase::PreRender, "PhysicsDebugDraw3D", physics_debug_draw);

        app.schedule
            .configure_set_order(Phase::FixedUpdate, "PhysicsCleanup3D", "PhysicsSync3D");
        app.schedule
            .configure_set_order(Phase::FixedUpdate, "PhysicsSync3D", "PhysicsStep3D");
        app.schedule.configure_set_order(
            Phase::FixedUpdate,
            "PhysicsStep3D",
            "PhysicsJointBreak3D",
        );
        app.schedule.configure_set_order(
            Phase::FixedUpdate,
            "PhysicsJointBreak3D",
            "PhysicsParentTransformCache3D",
        );
        app.schedule.configure_set_order(
            Phase::FixedUpdate,
            "PhysicsParentTransformCache3D",
            "PhysicsWriteback3D",
        );
    }
}

#[cfg(test)]
mod tests {
    use acacia_app::App;
    use acacia_node::{
        load_node, save_node, to_toml_string, NodeComponentRegistry, NodeDimension, NodePlugin,
    };
    use glam::{BVec3, Quat, Vec3};
    use uuid::Uuid;

    use super::Physics3DPlugin;
    use crate::backend::RapierBackend3D;
    use acacia_ecs::{
        FixedTimestep, GlobalTransform3D, LocalTransform3D, DEFAULT_FIXED_DELTA_SECS,
    };
    use acacia_physics3d::{
        BodyType, CharacterController3D, Collider3D, ColliderProps3D, CollisionMatrix3D,
        DebugDrawBuffer3D, ForceBuffer3D, Physics3DConfig, PhysicsDebugConfig3D, PhysicsWorld3D,
        Rigidbody3D,
    };

    fn make_app() -> App {
        let mut app = App::new();
        app.add_plugin(NodePlugin);
        app.add_plugin(Physics3DPlugin);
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

    #[test]
    fn plugin_registers_resources() {
        let app = make_app();

        assert!(app.world.get_resource::<PhysicsWorld3D>().is_some());
        assert!(app.world.get_resource::<Physics3DConfig>().is_some());
        assert!(app.world.get_resource::<ForceBuffer3D>().is_some());
        assert!(app.world.get_resource::<CollisionMatrix3D>().is_some());
        assert!(app.world.get_resource::<DebugDrawBuffer3D>().is_some());
        assert!(app.world.get_resource::<PhysicsDebugConfig3D>().is_some());
    }

    #[test]
    fn plugin_without_node_preserves_registration_for_later_node_plugin() {
        let mut app = App::new();
        app.add_plugin(Physics3DPlugin);
        app.add_plugin(NodePlugin);

        assert!(app.world.get_resource::<PhysicsWorld3D>().is_some());
        assert!(app.world.get_resource::<Physics3DConfig>().is_some());
        assert!(app
            .world
            .resource::<NodeComponentRegistry>()
            .get_by_name("Rigidbody3D")
            .is_some());
    }

    #[test]
    fn node_component_registration_creates_missing_registry() {
        let mut app = App::new();
        Physics3DPlugin::try_register_node_components(&mut app)
            .expect("missing node registry should be created");
        assert!(app
            .world
            .resource::<NodeComponentRegistry>()
            .get_by_name("Collider3D")
            .is_some());
    }

    #[test]
    fn plugin_node_components_save_and_load_with_stable_fields() {
        let mut app = make_app();

        let entity = app.world.spawn();
        app.world.assign_id(entity);
        app.world.add_component(entity, NodeDimension::D3);
        app.world
            .add_component(entity, LocalTransform3D::identity());
        app.world
            .add_component(entity, Collider3D::capsule(0.5, 0.25));
        app.world.add_component(
            entity,
            ColliderProps3D {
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

        let registry = app
            .world
            .remove_resource::<NodeComponentRegistry>()
            .unwrap();
        let node_file = save_node(
            &app.world,
            &registry,
            Uuid::new_v4(),
            "PhysicsNode",
            &[entity],
        )
        .expect("physics components should save");
        let toml = to_toml_string(&node_file).expect("node file should serialize");

        let mut loaded_app = make_app();
        let loaded_registry = loaded_app
            .world
            .remove_resource::<NodeComponentRegistry>()
            .unwrap();
        let load = load_node(&mut loaded_app.world, &loaded_registry, &toml)
            .expect("physics components should load");
        let loaded = load.root_entities[0];

        assert_eq!(
            loaded_app.world.get_component::<Collider3D>(loaded),
            Some(&Collider3D::capsule(0.5, 0.25))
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
        app.world
            .insert(entity, make_transform(Vec3::new(0.0, 10.0, 0.0)));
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
        app.world
            .insert(parent, make_transform(Vec3::new(5.0, 0.0, 0.0)));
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

        let cg = app.world.get::<GlobalTransform3D>(child).copied().unwrap();
        let cl = app.world.get::<LocalTransform3D>(child).copied().unwrap();
        let pg = app.world.get::<GlobalTransform3D>(parent).copied().unwrap();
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
        use acacia_physics3d::BodyType;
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
        app.world
            .insert(entity, make_transform(Vec3::new(0.0, 5.0, 0.0)));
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
        use acacia_physics3d::BodyType;
        let mut app = make_app();

        let entity = app.world.spawn();
        app.world.insert(
            entity,
            Rigidbody3D {
                body_type: BodyType::Kinematic,
                ..Rigidbody3D::default()
            },
        );
        app.world
            .insert(entity, make_transform(Vec3::new(0.0, 5.0, 0.0)));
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
        app.world
            .insert(entity, Collider3D::cuboid(Vec3::new(1.0, 1.0, 1.0)));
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
            let ch = backend
                .lookup_collider(entity)
                .expect("collider should exist");
            let col = backend
                .collider_set
                .get(ch)
                .expect("rapier collider present");
            assert!(
                col.shape().as_cuboid().is_some(),
                "initial shape should be a cuboid"
            );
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
            let ch = backend
                .lookup_collider(entity)
                .expect("collider should exist");
            let col = backend
                .collider_set
                .get(ch)
                .expect("rapier collider present");
            assert!(
                col.shape().as_ball().is_some(),
                "shape should have changed to a sphere"
            );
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
        app.world.resource_mut::<Physics3DConfig>().fixed_timestep = 1.0 / 120.0;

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
        app.world
            .resource_mut::<PhysicsWorld3D>()
            .set_velocity(entity, Vec3::X);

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
                .integration_parameters
                .dt,
            DEFAULT_FIXED_DELTA_SECS
        );
    }

    // -------------------------------------------------------------------
    // Collision-matrix wiring (authored matrix -> runtime filtering)
    // -------------------------------------------------------------------

    use acacia_ecs::tags::CollisionMatrices;
    use acacia_physics3d::Layers3D;

    /// Spawn a dynamic body with a sphere collider on `layer`, overlapping the
    /// origin. Two such bodies on top of each other contact unless their layer
    /// pair is disabled in the matrix.
    fn spawn_layered_body(app: &mut App, pos: Vec3, layer: u32) -> acacia_core::Entity {
        let e = app.world.spawn();
        app.world.insert(
            e,
            Rigidbody3D {
                gravity_scale: 0.0,
                ..Rigidbody3D::default()
            },
        );
        app.world.insert(e, Collider3D::sphere(0.5));
        app.world.insert(e, Layers3D::single(layer));
        app.world.insert(e, make_transform(pos));
        app.world.insert(e, make_global_transform(pos));
        e
    }

    /// Drain pending collision events from the physics world and return whether
    /// the two entities ever registered a contact pair this tick.
    fn pair_in_contact(app: &mut App, a: acacia_core::Entity, b: acacia_core::Entity) -> bool {
        let events = app
            .world
            .resource_mut::<PhysicsWorld3D>()
            .drain_collision_events();
        events.iter().any(|ev| {
            (ev.entity_a == a && ev.entity_b == b) || (ev.entity_a == b && ev.entity_b == a)
        })
    }

    #[test]
    fn apply_collision_matrix_system_copies_bridge_into_runtime_matrix() {
        let mut app = make_app();
        let mut bridge = CollisionMatrices::default();
        // Disable the (1,2) pair.
        bridge.matrix_3d[1] = u32::MAX & !(1 << 2);
        bridge.matrix_3d[2] = u32::MAX & !(1 << 1);
        app.world.insert_resource(bridge);

        // One tick runs the apply system inside PhysicsCleanup before sync.
        app.update();

        let matrix = app.world.resource::<CollisionMatrix3D>();
        assert!(!matrix.can_collide(1, 2), "(1,2) must be disabled");
        assert!(matrix.can_collide(0, 3), "untouched pairs still collide");
    }

    #[test]
    fn disabled_layer_pair_produces_no_contact() {
        let mut app = make_app();
        // Author a matrix that disables collisions between layers 1 and 2.
        let mut bridge = CollisionMatrices::default();
        bridge.matrix_3d[1] = u32::MAX & !(1 << 2);
        bridge.matrix_3d[2] = u32::MAX & !(1 << 1);
        app.world.insert_resource(bridge);

        let a = spawn_layered_body(&mut app, Vec3::ZERO, 1);
        let b = spawn_layered_body(&mut app, Vec3::new(0.1, 0.0, 0.0), 2);

        let mut contacted = false;
        for _ in 0..30 {
            app.update();
            if pair_in_contact(&mut app, a, b) {
                contacted = true;
            }
        }
        assert!(
            !contacted,
            "bodies on a disabled layer pair must not register contact"
        );
    }

    #[test]
    fn enabled_layer_pair_produces_contact() {
        let mut app = make_app();
        // Default bridge: all layers collide. Same two overlapping bodies.
        app.world.insert_resource(CollisionMatrices::default());

        let a = spawn_layered_body(&mut app, Vec3::ZERO, 1);
        let b = spawn_layered_body(&mut app, Vec3::new(0.1, 0.0, 0.0), 2);

        let mut contacted = false;
        for _ in 0..30 {
            app.update();
            if pair_in_contact(&mut app, a, b) {
                contacted = true;
                break;
            }
        }
        assert!(
            contacted,
            "bodies on an enabled layer pair must register contact"
        );
    }

    #[test]
    fn absent_bridge_keeps_default_all_collide() {
        // No CollisionMatrices resource inserted at all -> runtime matrix stays
        // at its all-collide default and overlapping bodies still contact.
        let mut app = make_app();
        let a = spawn_layered_body(&mut app, Vec3::ZERO, 1);
        let b = spawn_layered_body(&mut app, Vec3::new(0.1, 0.0, 0.0), 2);

        let mut contacted = false;
        for _ in 0..30 {
            app.update();
            if pair_in_contact(&mut app, a, b) {
                contacted = true;
                break;
            }
        }
        assert!(
            contacted,
            "with no authored matrix, all layers must collide as before"
        );
    }
}
