//! `PhysicsPlugin2D` — registers components, resources, systems, and settings.

use std::sync::Arc;

use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_node::NodeComponentRegistry;
use acacia_physics_core::CharacterMotionBuffer2D;
use acacia_physics_rapier::plugin::{MissingNodeComponentRegistryError, with_node_registry_or_insert};
use acacia_physics2d::components::{
    CharacterController2D, Collider2D, ColliderProps2D, Joint2D, PrevWorldTransform2D, Rigidbody2D, WorldId2D,
};
use acacia_physics2d::events::{CollisionEvent2D, JointBrokenEvent2D, TriggerEvent2D};
use acacia_physics2d::node_descriptors::{
    register_character_controller_descriptor_2d, register_collider_descriptor_2d,
    register_collider_props_descriptor_2d, register_rigidbody_descriptor_2d,
};
use acacia_physics2d::resources::{
    ForceBuffer2D, PhysicsParentTransformCache2D, PhysicsRoutingCache2D, PhysicsSettings2D, PhysicsWorlds2D,
};
use acacia_physics2d::systems::writeback::PhysicsWritebackScratch2D;
use acacia_physics2d::systems::{
    PhysicsSyncScratch2D, cache_parent_transforms_2d, character_clear_deactivated_2d, character_move_2d,
    joint_break_check_2d, joint_sync_2d, physics_cleanup_2d, physics_publish_events_2d, physics_step_2d,
    physics_sync_2d, physics_writeback_2d,
};
use acacia_physics2d::{PhysicsBackend2D, register_physics_2d_inspection};
use glam::Vec2;

use crate::backend::RapierBackend2D;

pub struct PhysicsPlugin2D;

impl PhysicsPlugin2D {
    pub fn try_register_node_components(app: &mut App) -> Result<(), MissingNodeComponentRegistryError> {
        with_node_registry_or_insert::<NodeComponentRegistry>(app, MissingNodeComponentRegistryError::TwoD, |reg| {
            register_rigidbody_descriptor_2d(reg);
            register_collider_descriptor_2d(reg);
            register_collider_props_descriptor_2d(reg);
            register_character_controller_descriptor_2d(reg);
        })
    }
}

impl Plugin for PhysicsPlugin2D {
    fn build(&self, app: &mut App) {
        if app.world.get_resource::<PhysicsWorlds2D>().is_some() {
            return;
        }

        app.world.register_component::<Rigidbody2D>("Rigidbody2D");
        app.world.register_component::<Collider2D>("Collider2D");
        app.world.register_component::<ColliderProps2D>("ColliderProps2D");
        app.world
            .register_component::<PrevWorldTransform2D>("PrevWorldTransform2D");
        app.world.register_component::<Joint2D>("Joint2D");
        app.world
            .register_component::<CharacterController2D>("CharacterController2D");

        if let Err(err) = Self::try_register_node_components(app) {
            tracing::warn!("{err}");
        }

        app.register_settings::<PhysicsSettings2D>();

        let cfg_gravity = app.world.resource::<PhysicsSettings2D>().gravity;
        let mut worlds = PhysicsWorlds2D::from_backend_factory(
            Arc::new(|_gravity: Vec2| -> Box<dyn PhysicsBackend2D> { Box::new(RapierBackend2D::new()) }),
            cfg_gravity,
        );
        worlds.get_or_default(WorldId2D(0));
        app.add_resource(worlds);
        app.add_resource(ForceBuffer2D::default());
        app.add_resource(PhysicsParentTransformCache2D::default());
        app.add_resource(PhysicsRoutingCache2D::default());
        app.add_resource(PhysicsSyncScratch2D::default());
        app.add_resource(PhysicsWritebackScratch2D::default());

        app.add_resource(CharacterMotionBuffer2D::new());
        register_physics_2d_inspection(&mut app.world);
        app.add_event::<CollisionEvent2D>();
        app.add_event::<TriggerEvent2D>();
        app.add_event::<JointBrokenEvent2D>();

        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "PhysicsCleanup2D", physics_cleanup_2d);
        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "PhysicsSync2D", physics_sync_2d);
        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "PhysicsSync2D", joint_sync_2d);
        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "PhysicsStep2D", physics_step_2d);
        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "PhysicsJointBreak2D", joint_break_check_2d);
        app.schedule.add_system_to_set(
            Phase::FixedUpdate,
            "PhysicsParentTransformCache2D",
            cache_parent_transforms_2d,
        );
        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "PhysicsWriteback2D", physics_writeback_2d);
        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "PhysicsPublishEvents2D", physics_publish_events_2d);

        app.schedule
            .add_system_to_set(Phase::Update, "CharacterMove2D", character_move_2d);
        app.schedule
            .add_system_to_set(Phase::Update, "CharacterMove2D", character_clear_deactivated_2d);

        app.schedule
            .configure_set_order(Phase::FixedUpdate, "PhysicsCleanup2D", "PhysicsSync2D");
        app.schedule
            .configure_set_order(Phase::FixedUpdate, "PhysicsSync2D", "PhysicsStep2D");
        app.schedule
            .configure_set_order(Phase::FixedUpdate, "PhysicsStep2D", "PhysicsJointBreak2D");
        app.schedule.configure_set_order(
            Phase::FixedUpdate,
            "PhysicsJointBreak2D",
            "PhysicsParentTransformCache2D",
        );
        app.schedule.configure_set_order(
            Phase::FixedUpdate,
            "PhysicsParentTransformCache2D",
            "PhysicsWriteback2D",
        );
        app.schedule
            .configure_set_order(Phase::FixedUpdate, "PhysicsWriteback2D", "PhysicsPublishEvents2D");
    }
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;
