//! `PhysicsPlugin2D` — registers components, resources, systems, and the
//! settings provider. Mirrors `crates/acacia-physics3d-rapier/src/plugin.rs`.

use std::sync::Arc;

use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_node::NodeComponentRegistry;
use glam::Vec2;

use acacia_physics2d::components::{
    CharacterController2D, Collider2D, ColliderProps2D, Joint2D, PrevGlobalTransform2D,
    Rigidbody2D, WorldId2D,
};
use acacia_physics2d::events::{CollisionEvent2D, JointBreakEvent2D, TriggerEvent2D};
use acacia_physics2d::layers::{CollisionMatrix2D, Layers2D};
use acacia_physics2d::node_descriptors::{
    register_character_controller_descriptor_2d, register_collider_descriptor_2d,
    register_collider_props_descriptor_2d, register_layers2d_descriptor_2d,
    register_rigidbody_descriptor_2d,
};
use acacia_physics2d::resources::{
    ForceBuffer2D, PhysicsConfig2D, PhysicsParentTransformCache2D, PhysicsRoutingCache2D,
    PhysicsWorlds2D,
};
use acacia_physics2d::systems::writeback::PhysicsWritebackScratch2D;
use acacia_physics2d::systems::{
    apply_collision_matrix_2d, cache_parent_transforms_2d, character_move_2d, joint_break_check_2d,
    joint_sync_2d, physics_cleanup_2d, physics_publish_events_2d, physics_step_2d, physics_sync_2d,
    physics_writeback_2d, CharacterMotionBuffer2D, PhysicsSyncScratch2D,
};
use acacia_physics2d::PhysicsBackend2D;

use crate::backend::RapierBackend2D;

pub struct PhysicsPlugin2D;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhysicsPluginError2D {
    MissingNodeComponentRegistry,
}

impl std::fmt::Display for PhysicsPluginError2D {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingNodeComponentRegistry => f.write_str(
                "NodeComponentRegistry is missing; add NodePlugin before PhysicsPlugin2D to enable physics2d component serialization",
            ),
        }
    }
}

impl std::error::Error for PhysicsPluginError2D {}

impl PhysicsPlugin2D {
    pub fn try_register_node_components(app: &mut App) -> Result<(), PhysicsPluginError2D> {
        if app.world.get_resource::<NodeComponentRegistry>().is_none() {
            app.world.insert_resource(NodeComponentRegistry::new());
        }
        let registry = app
            .world
            .get_resource_mut::<NodeComponentRegistry>()
            .ok_or(PhysicsPluginError2D::MissingNodeComponentRegistry)?;
        register_rigidbody_descriptor_2d(registry);
        register_collider_descriptor_2d(registry);
        register_collider_props_descriptor_2d(registry);
        register_layers2d_descriptor_2d(registry);
        register_character_controller_descriptor_2d(registry);
        Ok(())
    }
}

impl Plugin for PhysicsPlugin2D {
    fn build(&self, app: &mut App) {
        // Idempotency guard, mirroring `PhysicsPlugin3D::build`. `App::add_plugin`
        // does not deduplicate, so a second add would register every physics
        // system again and step the simulation twice per FixedUpdate tick. If
        // `PhysicsWorlds2D` is already present the plugin has already run, so
        // skip the duplicate registration.
        if app.world.get_resource::<PhysicsWorlds2D>().is_some() {
            return;
        }

        app.world.register_component::<Rigidbody2D>("Rigidbody2D");
        app.world.register_component::<Collider2D>("Collider2D");
        app.world
            .register_component::<ColliderProps2D>("ColliderProps2D");
        app.world
            .register_component::<PrevGlobalTransform2D>("PrevGlobalTransform2D");
        app.world.register_component::<Layers2D>("Layers2D");
        app.world.register_component::<Joint2D>("Joint2D");
        app.world
            .register_component::<CharacterController2D>("CharacterController2D");

        if let Err(err) = Self::try_register_node_components(app) {
            tracing::warn!("{err}");
        }

        app.register_settings::<PhysicsConfig2D>();

        let cfg_gravity = app.world.resource::<PhysicsConfig2D>().gravity;
        let mut worlds = PhysicsWorlds2D::from_backend_factory(
            Arc::new(|_gravity: Vec2| -> Box<dyn PhysicsBackend2D> {
                Box::new(RapierBackend2D::new())
            }),
            cfg_gravity,
        );
        // Ensure World 0 (the implicit default world) always exists so
        // gravity_pulls_dynamic_body_down etc. work without explicit setup.
        worlds.get_or_default(WorldId2D(0));
        app.add_resource(worlds);
        app.add_resource(ForceBuffer2D::default());
        app.add_resource(PhysicsParentTransformCache2D::default());
        app.add_resource(PhysicsRoutingCache2D::default());
        app.add_resource(PhysicsSyncScratch2D::default());
        app.add_resource(PhysicsWritebackScratch2D::default());
        app.add_resource(CollisionMatrix2D::default());
        app.add_resource(CharacterMotionBuffer2D::new());
        app.add_event::<CollisionEvent2D>();
        app.add_event::<TriggerEvent2D>();
        app.add_event::<JointBreakEvent2D>();

        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "PhysicsCleanup2D", physics_cleanup_2d);
        // Apply the authored 2D collision matrix into the runtime resource
        // before colliders are (re)built in PhysicsSync2D. PhysicsCleanup2D is
        // ordered before PhysicsSync2D, so this runs first.
        app.schedule.add_system_to_set(
            Phase::FixedUpdate,
            "PhysicsCleanup2D",
            apply_collision_matrix_2d,
        );
        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "PhysicsSync2D", physics_sync_2d);
        // JointSync2D shares the PhysicsSync2D set, matching the 3D ordering
        // where `joint_sync` is registered into `PhysicsSync` (see
        // `crates/acacia-physics3d-rapier/src/plugin.rs`).
        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "PhysicsSync2D", joint_sync_2d);
        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "PhysicsStep2D", physics_step_2d);
        // JointBreakCheck2D lives in its own set between Step and Writeback,
        // mirroring 3D's `PhysicsJointBreak` set placement.
        app.schedule.add_system_to_set(
            Phase::FixedUpdate,
            "PhysicsJointBreak2D",
            joint_break_check_2d,
        );
        app.schedule.add_system_to_set(
            Phase::FixedUpdate,
            "PhysicsParentTransformCache2D",
            cache_parent_transforms_2d,
        );
        app.schedule.add_system_to_set(
            Phase::FixedUpdate,
            "PhysicsWriteback2D",
            physics_writeback_2d,
        );
        app.schedule.add_system_to_set(
            Phase::FixedUpdate,
            "PhysicsPublishEvents2D",
            physics_publish_events_2d,
        );

        // CharacterMove2D runs in Phase::Update, matching the 3D analogue
        // (see `crates/acacia-physics3d-rapier/src/plugin.rs` — `character_move` is
        // registered into `Phase::Update`, not `FixedUpdate`). The corrected
        // LocalTransform2D position written here is picked up by the next
        // FixedUpdate's `physics_sync_2d`.
        app.schedule
            .add_system_to_set(Phase::Update, "CharacterMove2D", character_move_2d);

        app.schedule
            .configure_set_order(Phase::FixedUpdate, "PhysicsCleanup2D", "PhysicsSync2D");
        app.schedule
            .configure_set_order(Phase::FixedUpdate, "PhysicsSync2D", "PhysicsStep2D");
        app.schedule.configure_set_order(
            Phase::FixedUpdate,
            "PhysicsStep2D",
            "PhysicsJointBreak2D",
        );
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
        app.schedule.configure_set_order(
            Phase::FixedUpdate,
            "PhysicsWriteback2D",
            "PhysicsPublishEvents2D",
        );
    }
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;
