use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_node::NodeComponentRegistry;

use crate::backend::RapierBackend3D;
use acacia_physics3d::resources::PhysicsParentTransformCache3D;
use acacia_physics3d::systems::{apply_collision_matrix, cache_parent_transforms};
use acacia_physics3d::{
    character_move, joint_break_check, joint_sync, physics_cleanup, physics_debug_draw,
    physics_publish_events_3d, physics_step, physics_sync, physics_writeback,
    register_character_controller_descriptor, register_collider_descriptor,
    register_collider_props_descriptor, register_rigidbody_descriptor, CharacterController3D,
    CharacterMotionBuffer3D, Collider3D, ColliderProps3D, CollisionEvent3D, CollisionMatrix3D,
    DebugDrawBuffer3D, ForceBuffer3D, JointBrokenEvent3D, PhysicsConfig3D, PhysicsDebugConfig3D,
    PhysicsWorld3D, Rigidbody3D, TriggerEvent3D,
};

pub struct PhysicsPlugin3D;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhysicsPluginError3D {
    MissingNodeComponentRegistry,
}

impl std::fmt::Display for PhysicsPluginError3D {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingNodeComponentRegistry => f.write_str(
                "NodeComponentRegistry is missing; add NodePlugin before PhysicsPlugin to enable physics component serialization",
            ),
        }
    }
}

impl std::error::Error for PhysicsPluginError3D {}

impl PhysicsPlugin3D {
    pub fn try_register_node_components(app: &mut App) -> Result<(), PhysicsPluginError3D> {
        if app.world.get_resource::<NodeComponentRegistry>().is_none() {
            app.world.insert_resource(NodeComponentRegistry::new());
        }
        let registry = app
            .world
            .get_resource_mut::<NodeComponentRegistry>()
            .ok_or(PhysicsPluginError3D::MissingNodeComponentRegistry)?;
        register_collider_descriptor(registry);
        register_collider_props_descriptor(registry);
        register_rigidbody_descriptor(registry);
        register_character_controller_descriptor(registry);
        Ok(())
    }
}

impl Plugin for PhysicsPlugin3D {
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
            .register_component::<ColliderProps3D>("ColliderProps3D");
        app.world.register_component::<Rigidbody3D>("Rigidbody3D");
        app.world
            .register_component::<CharacterController3D>("CharacterController3D");

        if let Err(err) = Self::try_register_node_components(app) {
            tracing::warn!("{err}");
        }

        app.add_resource(PhysicsWorld3D::from_backend(Box::new(
            RapierBackend3D::new(),
        )));
        app.register_settings::<PhysicsConfig3D>();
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
        app.schedule.add_system_to_set(
            Phase::FixedUpdate,
            "PhysicsPublishEvents3D",
            physics_publish_events_3d,
        );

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
        app.schedule.configure_set_order(
            Phase::FixedUpdate,
            "PhysicsWriteback3D",
            "PhysicsPublishEvents3D",
        );
    }
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;
