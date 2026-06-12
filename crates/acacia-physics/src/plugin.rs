use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_node::NodeComponentRegistry;

use crate::components::{CharacterController3D, Collider, ColliderProps, Rigidbody3D};
use crate::events::{CollisionEvent, JointBrokenEvent, TriggerEvent};
use crate::layers::CollisionMatrix;
use crate::node_descriptors::{
    register_character_controller_descriptor, register_collider_descriptor,
    register_collider_props_descriptor, register_rigidbody_descriptor,
};
use crate::resources::debug::{DebugDrawBuffer, PhysicsDebugConfig};
use crate::resources::{ForceBuffer, PhysicsConfig, PhysicsParentTransformCache, PhysicsWorld};
use crate::systems::debug::physics_debug_draw;
use crate::systems::{
    cache_parent_transforms, character_move, joint_break_check, joint_sync, physics_cleanup,
    physics_step, physics_sync, physics_writeback, CharacterMotionBuffer,
};

pub struct PhysicsPlugin;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhysicsPluginError {
    MissingNodeComponentRegistry,
}

impl std::fmt::Display for PhysicsPluginError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingNodeComponentRegistry => f.write_str(
                "NodeComponentRegistry is missing; add NodePlugin before PhysicsPlugin to enable physics component serialization",
            ),
        }
    }
}

impl std::error::Error for PhysicsPluginError {}

impl PhysicsPlugin {
    pub fn try_register_node_components(app: &mut App) -> Result<(), PhysicsPluginError> {
        if app.world.get_resource::<NodeComponentRegistry>().is_none() {
            app.world.insert_resource(NodeComponentRegistry::new());
        }
        let registry = app
            .world
            .get_resource_mut::<NodeComponentRegistry>()
            .ok_or(PhysicsPluginError::MissingNodeComponentRegistry)?;
        register_collider_descriptor(registry);
        register_collider_props_descriptor(registry);
        register_rigidbody_descriptor(registry);
        register_character_controller_descriptor(registry);
        Ok(())
    }
}

impl Plugin for PhysicsPlugin {
    fn build(&self, app: &mut App) {
        app.world.register_component::<Collider>("Collider3D");
        app.world
            .register_component::<ColliderProps>("ColliderProps");
        app.world.register_component::<Rigidbody3D>("Rigidbody3D");
        app.world
            .register_component::<CharacterController3D>("CharacterController3D");

        if let Err(err) = Self::try_register_node_components(app) {
            tracing::warn!("{err}");
        }

        app.add_resource(PhysicsWorld::new());
        app.register_settings::<PhysicsConfig>();
        app.add_resource(ForceBuffer::new());
        app.add_resource(PhysicsParentTransformCache::default());
        app.add_resource(CharacterMotionBuffer::new());
        app.add_resource(CollisionMatrix::default());
        app.add_resource(DebugDrawBuffer::new());
        app.add_resource(PhysicsDebugConfig::default());

        app.add_event::<CollisionEvent>();
        app.add_event::<TriggerEvent>();
        app.add_event::<JointBrokenEvent>();

        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "PhysicsCleanup", physics_cleanup);
        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "PhysicsSync", physics_sync);
        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "PhysicsSync", joint_sync);
        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "PhysicsStep", physics_step);
        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "PhysicsJointBreak", joint_break_check);
        app.schedule.add_system_to_set(
            Phase::FixedUpdate,
            "PhysicsParentTransformCache",
            cache_parent_transforms,
        );
        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "PhysicsWriteback", physics_writeback);

        app.schedule
            .add_system_to_set(Phase::Update, "CharacterMove", character_move);

        app.schedule
            .add_system_to_set(Phase::PreRender, "PhysicsDebugDraw", physics_debug_draw);

        app.schedule
            .configure_set_order(Phase::FixedUpdate, "PhysicsCleanup", "PhysicsSync");
        app.schedule
            .configure_set_order(Phase::FixedUpdate, "PhysicsSync", "PhysicsStep");
        app.schedule
            .configure_set_order(Phase::FixedUpdate, "PhysicsStep", "PhysicsJointBreak");
        app.schedule.configure_set_order(
            Phase::FixedUpdate,
            "PhysicsJointBreak",
            "PhysicsParentTransformCache",
        );
        app.schedule.configure_set_order(
            Phase::FixedUpdate,
            "PhysicsParentTransformCache",
            "PhysicsWriteback",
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

    use super::PhysicsPlugin;
    use crate::components::{
        BodyType, CharacterController3D, Collider, ColliderProps, Rigidbody3D,
    };
    use crate::layers::CollisionMatrix;
    use crate::resources::debug::{DebugDrawBuffer, PhysicsDebugConfig};
    use crate::resources::{ForceBuffer, PhysicsConfig, PhysicsWorld};
    use acacia_ecs::{GlobalTransform3D, LocalTransform3D};

    fn make_app() -> App {
        let mut app = App::new();
        app.add_plugin(NodePlugin);
        app.add_plugin(PhysicsPlugin);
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

        assert!(app.world.get_resource::<PhysicsWorld>().is_some());
        assert!(app.world.get_resource::<PhysicsConfig>().is_some());
        assert!(app.world.get_resource::<ForceBuffer>().is_some());
        assert!(app.world.get_resource::<CollisionMatrix>().is_some());
        assert!(app.world.get_resource::<DebugDrawBuffer>().is_some());
        assert!(app.world.get_resource::<PhysicsDebugConfig>().is_some());
    }

    #[test]
    fn plugin_without_node_preserves_registration_for_later_node_plugin() {
        let mut app = App::new();
        app.add_plugin(PhysicsPlugin);
        app.add_plugin(NodePlugin);

        assert!(app.world.get_resource::<PhysicsWorld>().is_some());
        assert!(app.world.get_resource::<PhysicsConfig>().is_some());
        assert!(app
            .world
            .resource::<NodeComponentRegistry>()
            .get_by_name("Rigidbody3D")
            .is_some());
    }

    #[test]
    fn node_component_registration_creates_missing_registry() {
        let mut app = App::new();
        PhysicsPlugin::try_register_node_components(&mut app)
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
            .add_component(entity, Collider::capsule(0.5, 0.25));
        app.world.add_component(
            entity,
            ColliderProps {
                offset: Vec3::new(1.0, 2.0, 3.0),
                is_trigger: true,
                density: 2.5,
                contact_skin: 0.01,
                ..ColliderProps::default()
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
            loaded_app.world.get_component::<Collider>(loaded),
            Some(&Collider::capsule(0.5, 0.25))
        );
        let props = loaded_app
            .world
            .get_component::<ColliderProps>(loaded)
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
        app.world.insert(entity, Collider::sphere(0.5));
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
        app.world.insert(child, Collider::sphere(0.5));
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
            let physics_world = app.world.resource::<PhysicsWorld>();
            let body = physics_world.get_body(child).unwrap();
            crate::conversions::isometry_from_rapier(body.position()).0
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
        use crate::components::BodyType;
        let mut app = make_app();

        let entity = app.world.spawn();
        app.world.insert(
            entity,
            Rigidbody3D {
                body_type: BodyType::Static,
                ..Rigidbody3D::default()
            },
        );
        app.world.insert(entity, Collider::sphere(0.5));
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
        use crate::components::BodyType;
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
            .insert(entity, Collider::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        app.world.insert(entity, make_transform(Vec3::ZERO));
        app.world.insert(entity, make_global_transform(Vec3::ZERO));

        // Run a few frames so the body and collider are created in Rapier.
        for _ in 0..2 {
            app.update();
        }

        // Verify the initial collider is a cuboid.
        {
            let pw = app.world.resource::<PhysicsWorld>();
            let ch = pw.lookup_collider(entity).expect("collider should exist");
            let col = pw.collider_set.get(ch).expect("rapier collider present");
            assert!(
                col.shape().as_cuboid().is_some(),
                "initial shape should be a cuboid"
            );
        }

        // Change the collider to a sphere at runtime.
        app.world.insert(entity, Collider::sphere(2.0));

        // Run another frame to trigger change detection.
        app.update();

        // Verify the Rapier collider is now a ball.
        {
            let pw = app.world.resource::<PhysicsWorld>();
            let ch = pw.lookup_collider(entity).expect("collider should exist");
            let col = pw.collider_set.get(ch).expect("rapier collider present");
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
        app.world.insert(entity, Collider::sphere(0.5));
        app.world.insert(entity, make_transform(Vec3::ZERO));
        app.world.insert(entity, make_global_transform(Vec3::ZERO));

        {
            let buffer = app.world.resource_mut::<ForceBuffer>();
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
}
