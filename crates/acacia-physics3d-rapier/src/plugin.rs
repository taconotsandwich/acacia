use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_node::NodeComponentRegistry;
use acacia_physics_core::CharacterMotionBuffer3D;
use acacia_physics_rapier::plugin::{MissingNodeComponentRegistryError, with_node_registry_or_insert};
use acacia_physics3d::resources::PhysicsParentTransformCache3D;
use acacia_physics3d::systems::cache_parent_transforms;
use acacia_physics3d::{
    CharacterController3D, Collider3D, ColliderProps3D, CollisionEvent3D, DebugDrawBuffer, ForceBuffer3D, Joint3D,
    JointBrokenEvent3D, PhysicsDebugConfig, PhysicsSettings3D, PhysicsWorld3D, Rigidbody3D, TriggerEvent3D,
    character_clear_deactivated_3d, character_move_3d, joint_break_check_3d, joint_sync_3d, physics_cleanup_3d,
    physics_debug_draw, physics_publish_events_3d, physics_step_3d, physics_sync_3d, physics_writeback_3d,
    register_character_controller_descriptor_3d, register_collider_descriptor_3d,
    register_collider_props_descriptor_3d, register_physics_3d_inspection, register_rigidbody_descriptor_3d,
};

use crate::backend::RapierBackend3D;

pub struct PhysicsPlugin3D;

impl PhysicsPlugin3D {
    pub fn try_register_node_components(app: &mut App) -> Result<(), MissingNodeComponentRegistryError> {
        with_node_registry_or_insert::<NodeComponentRegistry>(app, MissingNodeComponentRegistryError::ThreeD, |reg| {
            register_collider_descriptor_3d(reg);
            register_collider_props_descriptor_3d(reg);
            register_rigidbody_descriptor_3d(reg);
            register_character_controller_descriptor_3d(reg);
        })
    }
}

impl Plugin for PhysicsPlugin3D {
    fn build(&self, app: &mut App) {
        if app.world.get_resource::<PhysicsWorld3D>().is_some() {
            return;
        }

        app.world.register_component::<Collider3D>("Collider3D");
        app.world.register_component::<ColliderProps3D>("ColliderProps3D");
        app.world.register_component::<Rigidbody3D>("Rigidbody3D");
        app.world
            .register_component::<CharacterController3D>("CharacterController3D");
        app.world.register_component::<Joint3D>("Joint3D");

        if let Err(err) = Self::try_register_node_components(app) {
            tracing::warn!("{err}");
        }

        app.add_resource(PhysicsWorld3D::from_backend(Box::new(RapierBackend3D::new())));
        app.register_settings::<PhysicsSettings3D>();
        app.add_resource(ForceBuffer3D::new());
        app.add_resource(PhysicsParentTransformCache3D::default());
        app.add_resource(CharacterMotionBuffer3D::new());
        app.add_resource(DebugDrawBuffer::new());
        app.add_resource(PhysicsDebugConfig::default());
        register_physics_3d_inspection(&mut app.world);

        app.add_event::<CollisionEvent3D>();
        app.add_event::<TriggerEvent3D>();
        app.add_event::<JointBrokenEvent3D>();

        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "PhysicsCleanup3D", physics_cleanup_3d);
        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "PhysicsSync3D", physics_sync_3d);
        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "PhysicsSync3D", joint_sync_3d);
        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "PhysicsStep3D", physics_step_3d);
        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "PhysicsJointBreak3D", joint_break_check_3d);
        app.schedule.add_system_to_set(
            Phase::FixedUpdate,
            "PhysicsParentTransformCache3D",
            cache_parent_transforms,
        );
        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "PhysicsWriteback3D", physics_writeback_3d);
        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "PhysicsPublishEvents3D", physics_publish_events_3d);

        app.schedule
            .add_system_to_set(Phase::Update, "CharacterMove", character_move_3d);
        app.schedule
            .add_system_to_set(Phase::Update, "CharacterMove", character_clear_deactivated_3d);

        app.schedule
            .add_system_to_set(Phase::PreRender, "PhysicsDebugDraw3D", physics_debug_draw);

        app.schedule
            .configure_set_order(Phase::FixedUpdate, "PhysicsCleanup3D", "PhysicsSync3D");
        app.schedule
            .configure_set_order(Phase::FixedUpdate, "PhysicsSync3D", "PhysicsStep3D");
        app.schedule
            .configure_set_order(Phase::FixedUpdate, "PhysicsStep3D", "PhysicsJointBreak3D");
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
        app.schedule
            .configure_set_order(Phase::FixedUpdate, "PhysicsWriteback3D", "PhysicsPublishEvents3D");
    }
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;
