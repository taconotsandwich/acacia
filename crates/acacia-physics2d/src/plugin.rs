//! `Physics2DPlugin` — registers components, resources, systems, and the
//! settings provider. Mirrors `crates/acacia-physics/src/plugin.rs`.

use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_node::NodeComponentRegistry;

use crate::components::{
    CharacterController2D, Collider2D, ColliderProps2D, Joint2D, PrevGlobalTransform2D,
    Rigidbody2D, World2DId,
};
use crate::events::{CollisionEvent2D, JointBreakEvent2D, TriggerEvent2D};
use crate::layers::{CollisionMatrix2D, Layers2D};
use crate::node_descriptors::{
    register_character_controller_descriptor_2d, register_collider_descriptor_2d,
    register_collider_props_descriptor_2d, register_layers2d_descriptor_2d,
    register_rigidbody_descriptor_2d,
};
use crate::resources::{
    ForceBuffer2D, Physics2DConfig, Physics2DRoutingCache, PhysicsParentTransformCache2D,
    PhysicsWorlds2D,
};
use crate::systems::writeback::PhysicsWritebackScratch2D;
use crate::systems::{
    apply_collision_matrix_2d, cache_parent_transforms_2d, character_move_2d, joint_break_check_2d,
    joint_sync_2d, physics_cleanup_2d, physics_publish_events_2d, physics_step_2d, physics_sync_2d,
    physics_writeback_2d, CharacterMotionBuffer2D, PhysicsSyncScratch2D,
};

pub struct Physics2DPlugin;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Physics2DPluginError {
    MissingNodeComponentRegistry,
}

impl std::fmt::Display for Physics2DPluginError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingNodeComponentRegistry => f.write_str(
                "NodeComponentRegistry is missing; add NodePlugin before Physics2DPlugin to enable physics2d component serialization",
            ),
        }
    }
}

impl std::error::Error for Physics2DPluginError {}

impl Physics2DPlugin {
    pub fn try_register_node_components(app: &mut App) -> Result<(), Physics2DPluginError> {
        if app.world.get_resource::<NodeComponentRegistry>().is_none() {
            app.world.insert_resource(NodeComponentRegistry::new());
        }
        let registry = app
            .world
            .get_resource_mut::<NodeComponentRegistry>()
            .ok_or(Physics2DPluginError::MissingNodeComponentRegistry)?;
        register_rigidbody_descriptor_2d(registry);
        register_collider_descriptor_2d(registry);
        register_collider_props_descriptor_2d(registry);
        register_layers2d_descriptor_2d(registry);
        register_character_controller_descriptor_2d(registry);
        Ok(())
    }
}

impl Plugin for Physics2DPlugin {
    fn build(&self, app: &mut App) {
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

        app.register_settings::<Physics2DConfig>();

        let cfg_gravity = app.world.resource::<Physics2DConfig>().gravity;
        let mut worlds = PhysicsWorlds2D::default();
        worlds.default_gravity = cfg_gravity;
        // Ensure World 0 (the implicit default world) always exists so
        // gravity_pulls_dynamic_body_down etc. work without explicit setup.
        worlds.get_or_default(World2DId(0));
        app.add_resource(worlds);
        app.add_resource(ForceBuffer2D::default());
        app.add_resource(PhysicsParentTransformCache2D::default());
        app.add_resource(Physics2DRoutingCache::default());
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
        // `crates/acacia-physics/src/plugin.rs`).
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
        // (see `crates/acacia-physics/src/plugin.rs` — `character_move` is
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
mod tests {
    use super::*;
    use acacia_app::App;
    use acacia_core::Entity;
    use acacia_ecs::{GlobalTransform2D, LocalTransform2D};
    use acacia_node::{NodeDimension, NodePlugin};
    use glam::{BVec2, Vec2};

    use crate::app_ext::{App2DPhysicsExt, App2DQueriesExt};
    use crate::components::{
        BodyType, Collider2D, ForceMode2D, Interpolation2D, PrevGlobalTransform2D, Rigidbody2D,
        World2DId,
    };
    use crate::events::{
        CollisionEvent2D, CollisionEventKind2D, TriggerEvent2D, TriggerEventKind2D,
    };
    use crate::layers::{CollisionMatrix2D, Layers2D};
    use crate::queries::{OverlapHit2D, PhysicsHit2D, PhysicsQuery2D, QueryShape2D};
    use crate::resources::{ForceBuffer2D, Physics2DConfig, PhysicsWorlds2D, SimulationMode};

    fn make_app() -> App {
        let mut app = App::new();
        app.add_plugin(NodePlugin);
        app.add_plugin(Physics2DPlugin);
        app.world
            .register_component::<LocalTransform2D>("LocalTransform2D");
        app.world
            .register_component::<GlobalTransform2D>("GlobalTransform2D");
        app
    }

    fn local(pos: Vec2) -> LocalTransform2D {
        LocalTransform2D {
            position: pos,
            rotation: 0.0,
            scale: Vec2::ONE,
        }
    }

    fn global(pos: Vec2) -> GlobalTransform2D {
        GlobalTransform2D {
            position: pos,
            rotation: 0.0,
            scale: Vec2::ONE,
        }
    }

    fn spawn_dynamic(app: &mut App, pos: Vec2) -> Entity {
        // A dynamic body needs a collider for rapier to assign it mass — a body
        // with no collider has zero mass and won't respond to gravity / forces.
        let e = app.world.spawn();
        app.world.insert(e, Rigidbody2D::default());
        app.world.insert(e, Collider2D::circle(0.5));
        app.world.insert(e, local(pos));
        app.world.insert(e, global(pos));
        e
    }

    fn body_pos(app: &App, e: Entity) -> Vec2 {
        app.world
            .get_component::<GlobalTransform2D>(e)
            .map(|gt| gt.position)
            .unwrap_or(Vec2::ZERO)
    }

    fn body_rot(app: &App, e: Entity) -> f32 {
        app.world
            .get_component::<GlobalTransform2D>(e)
            .map(|gt| gt.rotation)
            .unwrap_or(0.0)
    }

    // -------------------------------------------------------------------
    // Plugin / setup
    // -------------------------------------------------------------------

    #[test]
    fn plugin_registers_resources() {
        let app = make_app();
        assert!(app.world.get_resource::<PhysicsWorlds2D>().is_some());
        assert!(app.world.get_resource::<Physics2DConfig>().is_some());
        assert!(app.world.get_resource::<ForceBuffer2D>().is_some());
        assert!(app.world.get_resource::<PhysicsSyncScratch2D>().is_some());
        assert!(app
            .world
            .get_resource::<PhysicsWritebackScratch2D>()
            .is_some());
        let worlds = app.world.resource::<PhysicsWorlds2D>();
        assert!(worlds.contains(World2DId(0)));
    }

    #[test]
    fn plugin_without_node_preserves_registration_for_later_node_plugin() {
        let mut app = App::new();
        app.add_plugin(Physics2DPlugin);
        app.add_plugin(NodePlugin);
        assert!(app.world.get_resource::<PhysicsWorlds2D>().is_some());
    }

    #[test]
    fn plugin_node_components_save_and_load_with_stable_fields() {
        use acacia_node::{load_node, save_node, to_toml_string, NodeComponentRegistry};
        use uuid::Uuid;

        let mut app = make_app();
        let entity = app.world.spawn();
        app.world.assign_id(entity);
        app.world.add_component(entity, NodeDimension::D2);
        app.world
            .add_component(entity, LocalTransform2D::identity());
        app.world.add_component(
            entity,
            Rigidbody2D {
                body_type: BodyType::Kinematic,
                gravity_scale: 0.5,
                linear_damping: 0.1,
                angular_damping: 0.2,
                freeze_rotation: true,
                freeze_position: BVec2::new(false, true),
                ccd_enabled: true,
                mass_override: Some(12.0),
                world: World2DId(7),
                interpolation: Interpolation2D::Interpolate,
            },
        );
        app.world.add_component(entity, Collider2D::circle(0.5));
        app.world.add_component(
            entity,
            crate::components::ColliderProps2D {
                offset: Vec2::new(1.0, 2.0),
                is_trigger: true,
                material: crate::components::PhysicsMaterial2D::default(),
                density: 2.5,
                contact_skin: 0.01,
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
            "Physics2DNode",
            &[entity],
        )
        .expect("physics2d components should save");
        let toml = to_toml_string(&node_file).expect("node file should serialize");

        let mut loaded_app = make_app();
        let loaded_registry = loaded_app
            .world
            .remove_resource::<NodeComponentRegistry>()
            .unwrap();
        let load = load_node(&mut loaded_app.world, &loaded_registry, &toml)
            .expect("physics2d components should load");
        let loaded = load.root_entities[0];

        let body = loaded_app
            .world
            .get_component::<Rigidbody2D>(loaded)
            .expect("rigidbody2d should load");
        assert_eq!(body.body_type, BodyType::Kinematic);
        assert_eq!(body.gravity_scale, 0.5);
        assert_eq!(body.linear_damping, 0.1);
        assert_eq!(body.angular_damping, 0.2);
        assert!(body.freeze_rotation);
        assert_eq!(body.freeze_position, BVec2::new(false, true));
        assert!(body.ccd_enabled);
        assert_eq!(body.mass_override, Some(12.0));
        assert_eq!(body.world, World2DId(7));
        assert_eq!(body.interpolation, Interpolation2D::Interpolate);

        let col = loaded_app
            .world
            .get_component::<Collider2D>(loaded)
            .expect("collider2d should load");
        assert_eq!(*col, Collider2D::circle(0.5));

        let props = loaded_app
            .world
            .get_component::<crate::components::ColliderProps2D>(loaded)
            .expect("collider props should load");
        assert_eq!(props.offset, Vec2::new(1.0, 2.0));
        assert!(props.is_trigger);
        assert_eq!(props.density, 2.5);
        assert_eq!(props.contact_skin, 0.01);
    }

    // -------------------------------------------------------------------
    // Basic body behavior
    // -------------------------------------------------------------------

    #[test]
    fn gravity_pulls_dynamic_body_down() {
        let mut app = make_app();
        let e = spawn_dynamic(&mut app, Vec2::new(0.0, 10.0));
        for _ in 0..10 {
            app.update();
        }
        assert!(body_pos(&app, e).y < 10.0, "body should fall under gravity");
    }

    #[test]
    fn static_body_does_not_move() {
        let mut app = make_app();
        let e = app.world.spawn();
        app.world.insert(
            e,
            Rigidbody2D {
                body_type: BodyType::Static,
                ..Default::default()
            },
        );
        app.world.insert(e, local(Vec2::new(0.0, 5.0)));
        app.world.insert(e, global(Vec2::new(0.0, 5.0)));
        for _ in 0..10 {
            app.update();
        }
        let p = body_pos(&app, e);
        assert!(
            (p.y - 5.0).abs() < 1e-3,
            "static body should not move, y was {}",
            p.y
        );
    }

    #[test]
    fn kinematic_body_not_affected_by_gravity() {
        let mut app = make_app();
        let e = app.world.spawn();
        app.world.insert(
            e,
            Rigidbody2D {
                body_type: BodyType::Kinematic,
                ..Default::default()
            },
        );
        app.world.insert(e, local(Vec2::new(0.0, 5.0)));
        app.world.insert(e, global(Vec2::new(0.0, 5.0)));
        for _ in 0..10 {
            app.update();
        }
        let p = body_pos(&app, e);
        assert!(
            (p.y - 5.0).abs() < 1e-3,
            "kinematic body should not be pulled by gravity, y was {}",
            p.y
        );
    }

    #[test]
    fn dynamic_body_lands_on_static_floor() {
        let mut app = make_app();
        // Floor: static box, very wide, half-height 0.1, centered at y=0.
        let floor = app.world.spawn();
        app.world.insert(
            floor,
            Rigidbody2D {
                body_type: BodyType::Static,
                ..Default::default()
            },
        );
        app.world
            .insert(floor, Collider2D::rect(Vec2::new(10.0, 0.1)));
        app.world.insert(floor, local(Vec2::ZERO));
        app.world.insert(floor, global(Vec2::ZERO));

        // Ball: dynamic, radius 0.5, dropped from y=2.
        let ball = app.world.spawn();
        app.world.insert(ball, Rigidbody2D::default());
        app.world.insert(ball, Collider2D::circle(0.5));
        app.world.insert(ball, local(Vec2::new(0.0, 2.0)));
        app.world.insert(ball, global(Vec2::new(0.0, 2.0)));

        for _ in 0..120 {
            app.update();
        }
        let y = body_pos(&app, ball).y;
        assert!(
            (0.4..=0.8).contains(&y),
            "ball should rest on top of the floor (y in [0.4, 0.8]), got {}",
            y
        );
    }

    // -------------------------------------------------------------------
    // Per-field behavior
    // -------------------------------------------------------------------

    #[test]
    fn gravity_scale_two_falls_twice_as_far() {
        let mut app = make_app();
        let e1 = app.world.spawn();
        app.world.insert(e1, Rigidbody2D::default());
        app.world.insert(e1, Collider2D::circle(0.5));
        app.world.insert(e1, local(Vec2::new(0.0, 100.0)));
        app.world.insert(e1, global(Vec2::new(0.0, 100.0)));

        let e2 = app.world.spawn();
        app.world.insert(
            e2,
            Rigidbody2D {
                gravity_scale: 2.0,
                ..Default::default()
            },
        );
        app.world.insert(e2, Collider2D::circle(0.5));
        app.world.insert(e2, local(Vec2::new(5.0, 100.0)));
        app.world.insert(e2, global(Vec2::new(5.0, 100.0)));

        for _ in 0..10 {
            app.update();
        }
        let d1 = (100.0 - body_pos(&app, e1).y).max(1e-6);
        let d2 = 100.0 - body_pos(&app, e2).y;
        let ratio = d2 / d1;
        assert!(
            (1.8..=2.2).contains(&ratio),
            "expected ratio ≈ 2.0, got {}",
            ratio
        );
    }

    #[test]
    fn freeze_rotation_pins_angular_motion() {
        let mut app = make_app();
        let e = app.world.spawn();
        app.world.insert(
            e,
            Rigidbody2D {
                gravity_scale: 0.0,
                freeze_rotation: true,
                ..Default::default()
            },
        );
        app.world.insert(e, Collider2D::rect(Vec2::ONE));
        app.world.insert(e, local(Vec2::ZERO));
        app.world.insert(e, global(Vec2::ZERO));
        app.update();

        app.world
            .resource_mut::<ForceBuffer2D>()
            .add_torque_impulse(e, 100.0);
        for _ in 0..10 {
            app.update();
        }
        assert!(body_rot(&app, e).abs() < 1e-4);
    }

    #[test]
    fn linear_damping_slows_motion() {
        let mut app_undamped = make_app();
        let e_un = app_undamped.world.spawn();
        app_undamped.world.insert(
            e_un,
            Rigidbody2D {
                gravity_scale: 0.0,
                linear_damping: 0.0,
                ..Default::default()
            },
        );
        app_undamped.world.insert(e_un, Collider2D::circle(0.5));
        app_undamped.world.insert(e_un, local(Vec2::ZERO));
        app_undamped.world.insert(e_un, global(Vec2::ZERO));
        app_undamped.update();
        app_undamped
            .world
            .resource_mut::<ForceBuffer2D>()
            .add_impulse(e_un, Vec2::new(10.0, 0.0));
        for _ in 0..30 {
            app_undamped.update();
        }
        let dx_un = body_pos(&app_undamped, e_un).x;

        let mut app_damped = make_app();
        let e_d = app_damped.world.spawn();
        app_damped.world.insert(
            e_d,
            Rigidbody2D {
                gravity_scale: 0.0,
                linear_damping: 5.0,
                ..Default::default()
            },
        );
        app_damped.world.insert(e_d, Collider2D::circle(0.5));
        app_damped.world.insert(e_d, local(Vec2::ZERO));
        app_damped.world.insert(e_d, global(Vec2::ZERO));
        app_damped.update();
        app_damped
            .world
            .resource_mut::<ForceBuffer2D>()
            .add_impulse(e_d, Vec2::new(10.0, 0.0));
        for _ in 0..30 {
            app_damped.update();
        }
        let dx_d = body_pos(&app_damped, e_d).x;

        assert!(
            dx_d < dx_un * 0.5,
            "damped body should travel less than half as far: dx_un={}, dx_d={}",
            dx_un,
            dx_d
        );
    }

    #[test]
    fn angular_damping_slows_rotation() {
        let mut app_un = make_app();
        let e_un = app_un.world.spawn();
        app_un.world.insert(
            e_un,
            Rigidbody2D {
                gravity_scale: 0.0,
                angular_damping: 0.0,
                ..Default::default()
            },
        );
        app_un.world.insert(e_un, Collider2D::rect(Vec2::ONE));
        app_un.world.insert(e_un, local(Vec2::ZERO));
        app_un.world.insert(e_un, global(Vec2::ZERO));
        app_un.update();
        app_un
            .world
            .resource_mut::<ForceBuffer2D>()
            .add_torque_impulse(e_un, 10.0);
        for _ in 0..30 {
            app_un.update();
        }
        let rot_un = body_rot(&app_un, e_un).abs();

        let mut app_d = make_app();
        let e_d = app_d.world.spawn();
        app_d.world.insert(
            e_d,
            Rigidbody2D {
                gravity_scale: 0.0,
                angular_damping: 5.0,
                ..Default::default()
            },
        );
        app_d.world.insert(e_d, Collider2D::rect(Vec2::ONE));
        app_d.world.insert(e_d, local(Vec2::ZERO));
        app_d.world.insert(e_d, global(Vec2::ZERO));
        app_d.update();
        app_d
            .world
            .resource_mut::<ForceBuffer2D>()
            .add_torque_impulse(e_d, 10.0);
        for _ in 0..30 {
            app_d.update();
        }
        let rot_d = body_rot(&app_d, e_d).abs();

        assert!(
            rot_d < rot_un * 0.5,
            "damped body should rotate less than half as much: rot_un={}, rot_d={}",
            rot_un,
            rot_d
        );
    }

    #[test]
    fn mass_override_changes_acceleration() {
        // Same collider geometry / density / force; one body uses derived mass
        // (≈ π·0.25 for a unit-density circle of radius 0.5), the other forces
        // mass to 10. The heavy body should accelerate ~40× less.
        let mut app = make_app();
        let e_default = app.world.spawn();
        app.world.insert(
            e_default,
            Rigidbody2D {
                gravity_scale: 0.0,
                ..Default::default()
            },
        );
        app.world.insert(e_default, Collider2D::circle(0.5));
        app.world.insert(e_default, local(Vec2::ZERO));
        app.world.insert(e_default, global(Vec2::ZERO));

        let e_heavy = app.world.spawn();
        app.world.insert(
            e_heavy,
            Rigidbody2D {
                gravity_scale: 0.0,
                mass_override: Some(10.0),
                ..Default::default()
            },
        );
        app.world.insert(e_heavy, Collider2D::circle(0.5));
        app.world.insert(e_heavy, local(Vec2::new(2.0, 0.0)));
        app.world.insert(e_heavy, global(Vec2::new(2.0, 0.0)));

        app.update();
        {
            let buf = app.world.resource_mut::<ForceBuffer2D>();
            buf.add_impulse(e_default, Vec2::new(5.0, 0.0));
            buf.add_impulse(e_heavy, Vec2::new(5.0, 0.0));
        }
        for _ in 0..10 {
            app.update();
        }
        let dx_default = body_pos(&app, e_default).x.abs();
        let dx_heavy = (body_pos(&app, e_heavy).x - 2.0).abs();
        assert!(
            dx_heavy < dx_default * 0.25,
            "heavy body must accelerate far less: dx_default={}, dx_heavy={}",
            dx_default,
            dx_heavy
        );
    }

    #[test]
    fn freeze_position_x_pins_horizontal_motion() {
        let mut app = make_app();
        let e = app.world.spawn();
        app.world.insert(
            e,
            Rigidbody2D {
                gravity_scale: 0.0,
                freeze_position: BVec2::new(true, false),
                ..Default::default()
            },
        );
        app.world.insert(e, Collider2D::circle(0.5));
        app.world.insert(e, local(Vec2::ZERO));
        app.world.insert(e, global(Vec2::ZERO));
        app.update();

        app.world
            .resource_mut::<ForceBuffer2D>()
            .add_impulse(e, Vec2::new(100.0, 50.0));
        for _ in 0..10 {
            app.update();
        }
        let p = body_pos(&app, e);
        assert!(p.x.abs() < 1e-4, "X should be pinned, was {}", p.x);
        assert!(p.y.abs() > 0.0, "Y should have moved, was {}", p.y);
    }

    // -------------------------------------------------------------------
    // Forces
    // -------------------------------------------------------------------

    #[test]
    fn force_via_buffer_moves_body() {
        let mut app = make_app();
        let e = app.world.spawn();
        app.world.insert(
            e,
            Rigidbody2D {
                gravity_scale: 0.0,
                ..Default::default()
            },
        );
        app.world.insert(e, Collider2D::circle(0.5));
        app.world.insert(e, local(Vec2::ZERO));
        app.world.insert(e, global(Vec2::ZERO));
        app.update();

        app.world.resource_mut::<ForceBuffer2D>().add(
            e,
            Vec2::new(1000.0, 0.0),
            ForceMode2D::Force,
        );
        for _ in 0..5 {
            app.update();
        }
        assert!(body_pos(&app, e).x > 0.0);
    }

    #[test]
    fn impulse_via_buffer_moves_body() {
        let mut app = make_app();
        let e = app.world.spawn();
        app.world.insert(
            e,
            Rigidbody2D {
                gravity_scale: 0.0,
                ..Default::default()
            },
        );
        app.world.insert(e, Collider2D::circle(0.5));
        app.world.insert(e, local(Vec2::ZERO));
        app.world.insert(e, global(Vec2::ZERO));
        app.update();

        app.world.resource_mut::<ForceBuffer2D>().add(
            e,
            Vec2::new(10.0, 0.0),
            ForceMode2D::Impulse,
        );
        app.update();
        assert!(body_pos(&app, e).x > 0.0);
    }

    #[test]
    fn torque_impulse_via_buffer_rotates_body() {
        let mut app = make_app();
        let e = app.world.spawn();
        app.world.insert(
            e,
            Rigidbody2D {
                gravity_scale: 0.0,
                ..Default::default()
            },
        );
        app.world.insert(e, Collider2D::rect(Vec2::ONE));
        app.world.insert(e, local(Vec2::ZERO));
        app.world.insert(e, global(Vec2::ZERO));
        app.update();

        app.world
            .resource_mut::<ForceBuffer2D>()
            .add_torque_impulse(e, 10.0);
        for _ in 0..5 {
            app.update();
        }
        assert!(body_rot(&app, e).abs() > 0.0, "body should have rotated");
    }

    #[test]
    fn torque_via_buffer_rotates_body() {
        let mut app = make_app();
        let e = app.world.spawn();
        app.world.insert(
            e,
            Rigidbody2D {
                gravity_scale: 0.0,
                angular_damping: 0.0,
                ..Default::default()
            },
        );
        app.world.insert(e, Collider2D::rect(Vec2::ONE));
        app.world.insert(e, local(Vec2::ZERO));
        app.world.insert(e, global(Vec2::ZERO));
        app.update();

        // Add a continuous torque every frame so the body accumulates angular
        // velocity (rapier clears `add_torque` between steps).
        for _ in 0..10 {
            app.world
                .resource_mut::<ForceBuffer2D>()
                .add_torque(e, 50.0);
            app.update();
        }
        assert!(
            body_rot(&app, e).abs() > 1e-3,
            "body should have rotated under continuous torque, rot was {}",
            body_rot(&app, e)
        );
    }

    #[test]
    fn force_at_point_torques_body() {
        // Apply an off-center impulse to a square body. The body should both
        // translate (linear component) AND rotate (torque arm from offset).
        let mut app = make_app();
        let e = app.world.spawn();
        app.world.insert(
            e,
            Rigidbody2D {
                gravity_scale: 0.0,
                angular_damping: 0.0,
                ..Default::default()
            },
        );
        app.world.insert(e, Collider2D::rect(Vec2::ONE));
        app.world.insert(e, local(Vec2::ZERO));
        app.world.insert(e, global(Vec2::ZERO));
        app.update();

        // Impulse along +X applied at world-space point (0, 1), i.e. above the
        // body's center of mass. Creates a CCW torque arm.
        app.world
            .resource_mut::<ForceBuffer2D>()
            .add_impulse_at_point(e, Vec2::new(5.0, 0.0), Vec2::new(0.0, 1.0));
        for _ in 0..5 {
            app.update();
        }
        let p = body_pos(&app, e);
        let r = body_rot(&app, e);
        assert!(p.x > 0.0, "body should translate along +X, x was {}", p.x);
        assert!(
            r.abs() > 1e-4,
            "off-center impulse must produce rotation, rot was {}",
            r
        );
    }

    // -------------------------------------------------------------------
    // Lifecycle / change detection
    // -------------------------------------------------------------------

    #[test]
    fn collider_shape_change_detected_at_runtime() {
        let mut app = make_app();
        let e = app.world.spawn();
        app.world.insert(e, Rigidbody2D::default());
        app.world.insert(e, Collider2D::rect(Vec2::ONE));
        app.world.insert(e, local(Vec2::ZERO));
        app.world.insert(e, global(Vec2::ZERO));
        for _ in 0..2 {
            app.update();
        }
        {
            let pw = app
                .world
                .resource::<PhysicsWorlds2D>()
                .get(World2DId(0))
                .unwrap();
            let ch = pw.lookup_collider(e).expect("collider should exist");
            let col = pw.collider_set.get(ch).expect("rapier collider present");
            assert!(
                col.shape().as_cuboid().is_some(),
                "initial shape should be a cuboid"
            );
        }

        app.world.insert(e, Collider2D::circle(2.0));
        app.update();

        let pw = app
            .world
            .resource::<PhysicsWorlds2D>()
            .get(World2DId(0))
            .unwrap();
        let ch = pw.lookup_collider(e).expect("collider should exist");
        let col = pw.collider_set.get(ch).expect("rapier collider present");
        let ball = col.shape().as_ball().expect("shape should be a ball now");
        assert!(
            (ball.radius - 2.0).abs() < 1e-5,
            "radius should be 2.0, got {}",
            ball.radius
        );
    }

    #[test]
    fn writeback_updates_global_transform() {
        // After one tick the writeback should set GlobalTransform2D to the
        // current rapier body pose, so the next FixedUpdate's sync sees it.
        let mut app = make_app();
        let e = spawn_dynamic(&mut app, Vec2::new(0.0, 10.0));
        app.update();
        let gt_after_tick = app
            .world
            .get_component::<GlobalTransform2D>(e)
            .copied()
            .unwrap();
        let pw = app
            .world
            .resource::<PhysicsWorlds2D>()
            .get(World2DId(0))
            .unwrap();
        let body_handle = pw.lookup_body(e).unwrap();
        let body = pw.rigid_body_set.get(body_handle).unwrap();
        let pose = body.position();
        assert!(
            (gt_after_tick.position.x - pose.translation.x).abs() < 1e-4
                && (gt_after_tick.position.y - pose.translation.y).abs() < 1e-4,
            "GlobalTransform2D must match rapier body pose after writeback: gt={:?}, pose=({}, {})",
            gt_after_tick.position,
            pose.translation.x,
            pose.translation.y
        );
    }

    #[test]
    fn writeback_local_space_under_parent() {
        // Static parent (with Rigidbody2D, so it has a rapier body) at world
        // (10, 0). Dynamic child at world (10, 0). Tick under gravity. Child
        // falls; its LocalTransform2D should reflect parent-relative offset
        // (0, negative); its GlobalTransform2D.x stays at 10.
        let mut app = make_app();

        let parent = app.world.spawn();
        app.world.insert(
            parent,
            Rigidbody2D {
                body_type: BodyType::Static,
                ..Default::default()
            },
        );
        app.world.insert(parent, Collider2D::circle(0.1));
        app.world.insert(parent, local(Vec2::new(10.0, 0.0)));
        app.world.insert(parent, global(Vec2::new(10.0, 0.0)));

        let child = app.world.spawn();
        app.world.insert(child, Rigidbody2D::default());
        app.world.insert(child, Collider2D::circle(0.1));
        app.world.insert(child, local(Vec2::ZERO));
        app.world.insert(child, global(Vec2::new(10.0, 0.0)));
        app.world.set_parent(child, parent);

        for _ in 0..10 {
            app.update();
        }

        let child_global = app
            .world
            .get_component::<GlobalTransform2D>(child)
            .copied()
            .unwrap();
        let child_local = app
            .world
            .get_component::<LocalTransform2D>(child)
            .copied()
            .unwrap();
        assert!(
            (child_global.position.x - 10.0).abs() < 1e-3,
            "child x should stay at 10, was {}",
            child_global.position.x
        );
        assert!(
            child_local.position.y < 0.0,
            "child local y should be negative (relative to static parent), was {}",
            child_local.position.y
        );
        // Parent-relative x is zero (no horizontal motion); both parent and
        // child are at x=10 in world space.
        assert!(
            child_local.position.x.abs() < 1e-3,
            "child local x should be ~0, was {}",
            child_local.position.x
        );
    }

    #[test]
    fn writeback_with_no_physics_parent() {
        // Parent is a pure-transform node (no Rigidbody2D). Child has a body.
        // Writeback should keep the body's world-space pose in GlobalTransform2D
        // while writing LocalTransform2D relative to the transform-only parent.
        let mut app = make_app();

        let parent = app.world.spawn();
        app.world.insert(parent, local(Vec2::new(5.0, 0.0)));
        app.world.insert(parent, global(Vec2::new(5.0, 0.0)));

        let child = app.world.spawn();
        app.world.insert(child, Rigidbody2D::default());
        app.world.insert(child, Collider2D::circle(0.5));
        app.world.insert(child, local(Vec2::ZERO));
        app.world.insert(child, global(Vec2::new(0.0, 10.0)));
        app.world.set_parent(child, parent);

        for _ in 0..5 {
            app.update();
        }

        let cg = app
            .world
            .get_component::<GlobalTransform2D>(child)
            .copied()
            .unwrap();
        let cl = app
            .world
            .get_component::<LocalTransform2D>(child)
            .copied()
            .unwrap();
        let pg = app
            .world
            .get_component::<GlobalTransform2D>(parent)
            .copied()
            .unwrap();
        let body_pos = {
            let worlds = app.world.resource::<PhysicsWorlds2D>();
            let w = worlds.get(World2DId(0)).unwrap();
            let body = w.rigid_body_set.get(w.lookup_body(child).unwrap()).unwrap();
            crate::conversions::pos_angle_from_pose(body.position()).0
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
    fn despawn_cleans_up_rapier_handles() {
        let mut app = make_app();
        let e1 = spawn_dynamic(&mut app, Vec2::ZERO);
        let _e2 = spawn_dynamic(&mut app, Vec2::new(1.0, 0.0));
        let e3 = spawn_dynamic(&mut app, Vec2::new(2.0, 0.0));
        app.update();
        assert_eq!(
            app.world
                .resource::<PhysicsWorlds2D>()
                .get(World2DId(0))
                .unwrap()
                .body_count(),
            3
        );
        app.world.despawn(e1);
        app.world.despawn(e3);
        app.update();
        let w = app.world.resource::<PhysicsWorlds2D>();
        let w0 = w.get(World2DId(0)).unwrap();
        assert_eq!(w0.body_count(), 1);
        assert!(w0.lookup_body(e1).is_none());
        assert!(w0.lookup_body(e3).is_none());
    }

    // -------------------------------------------------------------------
    // Extension 1 — Simulate(dt)
    // -------------------------------------------------------------------

    #[test]
    fn simulate_skips_step_when_mode_is_script() {
        let mut app = make_app();
        let e = spawn_dynamic(&mut app, Vec2::new(0.0, 10.0));

        // Switch to Script mode AFTER the body is registered.
        app.world.resource_mut::<Physics2DConfig>().simulation_mode = SimulationMode::Script;

        for _ in 0..10 {
            app.update();
        }
        let p = body_pos(&app, e);
        assert!(
            (p.y - 10.0).abs() < 1e-3,
            "engine driver shouldn't step in Script mode"
        );

        for _ in 0..5 {
            app.physics2d_simulate(0.016);
        }
        assert!(
            body_pos(&app, e).y < 10.0,
            "manual simulate should advance physics"
        );
    }

    #[test]
    fn simulate_warns_and_no_ops_in_fixed_update_mode() {
        let mut app = make_app();
        let e = spawn_dynamic(&mut app, Vec2::new(0.0, 10.0));
        let initial = body_pos(&app, e).y;
        // Default mode is FixedUpdate.
        app.physics2d_simulate(0.016);
        let after = body_pos(&app, e).y;
        assert!(
            (after - initial).abs() < 1e-6,
            "guarded helper must not step"
        );
    }

    #[test]
    fn simulate_with_variable_dt_scales_motion() {
        // Two independent apps in Script mode. Each gets an identical impulse,
        // then a single simulate step. The one stepped at 4× dt should travel
        // ~4× as far (displacement is linear in dt for constant velocity).
        let mut app_small = make_app();
        app_small
            .world
            .resource_mut::<Physics2DConfig>()
            .simulation_mode = SimulationMode::Script;
        let e_small = app_small.world.spawn();
        app_small.world.insert(
            e_small,
            Rigidbody2D {
                gravity_scale: 0.0,
                ..Default::default()
            },
        );
        app_small.world.insert(e_small, Collider2D::circle(0.5));
        app_small.world.insert(e_small, local(Vec2::ZERO));
        app_small.world.insert(e_small, global(Vec2::ZERO));
        app_small
            .world
            .resource_mut::<ForceBuffer2D>()
            .add_impulse(e_small, Vec2::new(10.0, 0.0));
        app_small.physics2d_simulate(0.008);
        let dx_small = body_pos(&app_small, e_small).x;

        let mut app_large = make_app();
        app_large
            .world
            .resource_mut::<Physics2DConfig>()
            .simulation_mode = SimulationMode::Script;
        let e_large = app_large.world.spawn();
        app_large.world.insert(
            e_large,
            Rigidbody2D {
                gravity_scale: 0.0,
                ..Default::default()
            },
        );
        app_large.world.insert(e_large, Collider2D::circle(0.5));
        app_large.world.insert(e_large, local(Vec2::ZERO));
        app_large.world.insert(e_large, global(Vec2::ZERO));
        app_large
            .world
            .resource_mut::<ForceBuffer2D>()
            .add_impulse(e_large, Vec2::new(10.0, 0.0));
        app_large.physics2d_simulate(0.032);
        let dx_large = body_pos(&app_large, e_large).x;

        let ratio = dx_large / dx_small.max(1e-6);
        assert!(
            (3.6..=4.4).contains(&ratio),
            "displacement ratio should be ≈ 4 (dt ratio), got {} (small={}, large={})",
            ratio,
            dx_small,
            dx_large
        );
    }

    #[test]
    fn engine_drives_simulation_in_fixed_update_mode() {
        // Default mode is FixedUpdate. update() must advance physics — confirms
        // the simulate-helper mode-guard doesn't block the scheduled step.
        let mut app = make_app();
        assert_eq!(
            app.world.resource::<Physics2DConfig>().simulation_mode,
            SimulationMode::FixedUpdate
        );
        let e = spawn_dynamic(&mut app, Vec2::new(0.0, 10.0));
        for _ in 0..10 {
            app.update();
        }
        assert!(body_pos(&app, e).y < 10.0, "engine must drive physics");
    }

    // -------------------------------------------------------------------
    // Extension 2 — Multi-world
    // -------------------------------------------------------------------

    #[test]
    fn multi_world_lazy_creation() {
        let mut app = make_app();
        assert!(app
            .world
            .resource::<PhysicsWorlds2D>()
            .contains(World2DId(0)));
        assert!(!app
            .world
            .resource::<PhysicsWorlds2D>()
            .contains(World2DId(7)));

        let e = app.world.spawn();
        app.world.insert(
            e,
            Rigidbody2D {
                world: World2DId(7),
                ..Default::default()
            },
        );
        app.world.insert(e, local(Vec2::ZERO));
        app.world.insert(e, global(Vec2::ZERO));
        app.update();
        assert!(app
            .world
            .resource::<PhysicsWorlds2D>()
            .contains(World2DId(7)));
    }

    #[test]
    fn worlds_isolate_simulation() {
        let mut app = make_app();
        // Pre-create world 1 with zero gravity BEFORE the first sync so its
        // body never gains velocity from default gravity.
        app.world
            .resource_mut::<PhysicsWorlds2D>()
            .get_or_default(World2DId(1))
            .gravity = Vec2::ZERO;

        let e0 = spawn_dynamic(&mut app, Vec2::new(0.0, 10.0));
        let e1 = app.world.spawn();
        app.world.insert(
            e1,
            Rigidbody2D {
                world: World2DId(1),
                ..Default::default()
            },
        );
        app.world.insert(e1, Collider2D::circle(0.5));
        app.world.insert(e1, local(Vec2::new(0.0, 10.0)));
        app.world.insert(e1, global(Vec2::new(0.0, 10.0)));

        for _ in 0..10 {
            app.update();
        }
        assert!(body_pos(&app, e0).y < 10.0, "world 0 should fall");
        assert!(
            (body_pos(&app, e1).y - 10.0).abs() < 1e-3,
            "world 1 should stay (gravity zeroed), y was {}",
            body_pos(&app, e1).y
        );
    }

    #[test]
    fn runtime_gravity_change_does_not_affect_existing_world() {
        let mut app = make_app();
        let original = app
            .world
            .resource::<PhysicsWorlds2D>()
            .get(World2DId(0))
            .unwrap()
            .gravity;
        app.world.resource_mut::<Physics2DConfig>().gravity = Vec2::new(0.0, -1.0);
        let after = app
            .world
            .resource::<PhysicsWorlds2D>()
            .get(World2DId(0))
            .unwrap()
            .gravity;
        assert_eq!(original, after, "existing world's gravity must not change");
    }

    #[test]
    fn default_gravity_propagates_to_new_worlds() {
        // Insert Physics2DConfig with a custom gravity BEFORE Physics2DPlugin
        // builds; register_settings will see it and skip its own default.
        let mut app = App::new();
        app.add_plugin(NodePlugin);
        app.world.insert_resource(Physics2DConfig {
            gravity: Vec2::new(0.0, -20.0),
            ..Default::default()
        });
        app.add_plugin(Physics2DPlugin);
        app.world
            .register_component::<LocalTransform2D>("LocalTransform2D");
        app.world
            .register_component::<GlobalTransform2D>("GlobalTransform2D");

        // World 0 (created at plugin build) should have inherited the custom gravity.
        let g0 = app
            .world
            .resource::<PhysicsWorlds2D>()
            .get(World2DId(0))
            .unwrap()
            .gravity;
        assert_eq!(g0, Vec2::new(0.0, -20.0));

        // A lazily-created world should also inherit it via default_gravity.
        let g3 = app
            .world
            .resource_mut::<PhysicsWorlds2D>()
            .get_or_default(World2DId(3))
            .gravity;
        assert_eq!(g3, Vec2::new(0.0, -20.0));
    }

    #[test]
    fn body_migrates_between_worlds() {
        let mut app = make_app();
        let e = spawn_dynamic(&mut app, Vec2::ZERO);
        app.update();
        assert!(app
            .world
            .resource::<PhysicsWorlds2D>()
            .get(World2DId(0))
            .unwrap()
            .lookup_body(e)
            .is_some());

        // Migrate to world 1.
        app.world.get_component_mut::<Rigidbody2D>(e).unwrap().world = World2DId(1);
        app.update();

        let pw = app.world.resource::<PhysicsWorlds2D>();
        assert!(
            pw.get(World2DId(0)).unwrap().lookup_body(e).is_none(),
            "body must not remain in old world after migration"
        );
        assert!(
            pw.get(World2DId(1))
                .map(|w| w.lookup_body(e).is_some())
                .unwrap_or(false),
            "body must be present in new world"
        );
    }

    // -------------------------------------------------------------------
    // Extension 3 — Interpolation
    // -------------------------------------------------------------------

    #[test]
    fn interpolation_shadow_present_regardless_of_mode() {
        let mut app = make_app();
        let e = spawn_dynamic(&mut app, Vec2::ZERO);
        app.update();
        assert!(app
            .world
            .get_component::<PrevGlobalTransform2D>(e)
            .is_some());
    }

    // Helper resource for `physics_step_does_not_see_in_frame_spawns`. Stores
    // the entity reserved by the spawn-once system so the test can inspect it
    // across ticks.
    #[derive(Default)]
    struct SpawnedTestEntity(Option<Entity>);
    impl acacia_ecs::Resource for SpawnedTestEntity {}

    #[test]
    fn physics_step_does_not_see_in_frame_spawns() {
        use acacia_ecs::system::param::ResMut;
        use acacia_ecs::Commands;

        let mut app = make_app();
        app.world.insert_resource(SpawnedTestEntity::default());

        fn spawn_once(mut commands: Commands, mut state: ResMut<SpawnedTestEntity>) {
            if state.0.is_some() {
                return;
            }
            let e = commands.spawn_empty();
            commands.insert(e, Rigidbody2D::default());
            commands.insert(e, Collider2D::circle(0.5));
            commands.insert(
                e,
                LocalTransform2D {
                    position: Vec2::new(0.0, 10.0),
                    rotation: 0.0,
                    scale: Vec2::ONE,
                },
            );
            commands.insert(
                e,
                GlobalTransform2D {
                    position: Vec2::new(0.0, 10.0),
                    rotation: 0.0,
                    scale: Vec2::ONE,
                },
            );
            state.0 = Some(e);
        }

        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "TestSpawn2D", spawn_once);
        // Both calls required: add_system_to_set populates label_to_idx,
        // configure_set_order is a no-op otherwise.
        app.schedule
            .configure_set_order(Phase::FixedUpdate, "PhysicsWriteback2D", "TestSpawn2D");

        // Tick 1: spawn_once queues the deferred commands AFTER the physics
        // systems have run. After this tick, the entity is alive in ECS but no
        // rapier body has been created yet (sync ran before spawn this frame).
        app.update();
        let e = app
            .world
            .resource::<SpawnedTestEntity>()
            .0
            .expect("spawn_once must have reserved an entity by tick 1");
        let pw = app.world.resource::<PhysicsWorlds2D>();
        assert!(
            pw.get(World2DId(0)).unwrap().lookup_body(e).is_none(),
            "physics_step should not see in-frame spawns; rapier body should be absent after tick 1"
        );

        // Tick 2: sync runs AFTER tick 1's command flush, sees the entity,
        // creates the rapier body.
        app.update();
        let pw = app.world.resource::<PhysicsWorlds2D>();
        assert!(
            pw.get(World2DId(0)).unwrap().lookup_body(e).is_some(),
            "rapier body should exist after tick 2 (sync caught up post-flush)"
        );
    }

    #[test]
    fn interpolation_toggle_refreshes_prev() {
        // 30 ticks in None mode (body falls noticeably), then toggle to
        // Interpolate and tick once more. Prev should reflect the global from
        // the previous tick, not the spawn position — writeback
        // unconditionally tracks the previous frame's global so this holds
        // across the mode change.
        let mut app = make_app();
        let e = app.world.spawn();
        app.world.insert(
            e,
            Rigidbody2D {
                interpolation: Interpolation2D::None,
                ..Default::default()
            },
        );
        app.world.insert(e, Collider2D::circle(0.5));
        app.world.insert(e, local(Vec2::new(0.0, 10.0)));
        app.world.insert(e, global(Vec2::new(0.0, 10.0)));
        for _ in 0..30 {
            app.update();
        }
        let g_after5 = body_pos(&app, e).y;
        assert!(
            g_after5 < 9.5,
            "body should have fallen during warm-up, y was {}",
            g_after5
        );

        // Toggle to Interpolate then tick once.
        app.world
            .get_component_mut::<Rigidbody2D>(e)
            .unwrap()
            .interpolation = Interpolation2D::Interpolate;
        app.update();

        let prev_y = app
            .world
            .get_component::<PrevGlobalTransform2D>(e)
            .unwrap()
            .position
            .y;
        assert!(
            (prev_y - g_after5).abs() < 1e-3,
            "prev should hold prior tick's global (={}), not spawn (=10): got {}",
            g_after5,
            prev_y
        );
        assert!(
            (prev_y - 10.0).abs() > 0.1,
            "prev must not be the spawn position: prev_y was {}",
            prev_y
        );
    }

    #[test]
    fn interpolation_shadow_writes_previous_frame_after_each_tick() {
        let mut app = make_app();
        let e = app.world.spawn();
        app.world.insert(
            e,
            Rigidbody2D {
                interpolation: Interpolation2D::Interpolate,
                ..Default::default()
            },
        );
        app.world.insert(e, Collider2D::circle(0.5));
        app.world.insert(e, local(Vec2::new(0.0, 10.0)));
        app.world.insert(e, global(Vec2::new(0.0, 10.0)));

        app.update();
        let g1 = body_pos(&app, e).y;
        app.update();
        let g2 = body_pos(&app, e).y;
        let p2 = app
            .world
            .get_component::<PrevGlobalTransform2D>(e)
            .unwrap()
            .position
            .y;
        assert!(
            (p2 - g1).abs() < 1e-3,
            "prev (after tick 2) should equal global from tick 1: prev={}, g1={}",
            p2,
            g1
        );
        assert!(
            (g2 - p2).abs() > 1e-4,
            "current global should differ from prev: g2={}, p2={}",
            g2,
            p2
        );
    }

    // ---------------------------------------------------------------------
    // Slice B1 — Events
    // ---------------------------------------------------------------------

    /// Drop a dynamic ball onto a static floor and tick enough frames for them
    /// to collide. Returns (app, ball, floor).
    fn make_ball_on_floor(initial_y: f32) -> (App, Entity, Entity) {
        let mut app = make_app();
        let floor = app.world.spawn();
        app.world.insert(
            floor,
            Rigidbody2D {
                body_type: BodyType::Static,
                ..Default::default()
            },
        );
        app.world
            .insert(floor, Collider2D::rect(Vec2::new(10.0, 0.1)));
        app.world.insert(floor, local(Vec2::ZERO));
        app.world.insert(floor, global(Vec2::ZERO));

        let ball = app.world.spawn();
        app.world.insert(ball, Rigidbody2D::default());
        app.world.insert(ball, Collider2D::circle(0.5));
        app.world.insert(ball, local(Vec2::new(0.0, initial_y)));
        app.world.insert(ball, global(Vec2::new(0.0, initial_y)));
        (app, ball, floor)
    }

    fn collision_events(app: &App) -> Vec<CollisionEvent2D> {
        app.world
            .read_events::<CollisionEvent2D>()
            .map(|s| s.to_vec())
            .unwrap_or_default()
    }

    fn trigger_events(app: &App) -> Vec<TriggerEvent2D> {
        app.world
            .read_events::<TriggerEvent2D>()
            .map(|s| s.to_vec())
            .unwrap_or_default()
    }

    #[test]
    fn plugin_registers_new_resources_and_events() {
        let app = make_app();
        assert!(app.world.get_resource::<CollisionMatrix2D>().is_some());
        // EventReader-backed read_events returns Some([]) when the event type
        // is registered but no events have been sent.
        assert!(app.world.read_events::<CollisionEvent2D>().is_some());
        assert!(app.world.read_events::<TriggerEvent2D>().is_some());
    }

    #[test]
    fn collision_enter_event_fires_on_first_contact() {
        let (mut app, ball, floor) = make_ball_on_floor(1.5);
        // Tick until contact happens. Default gravity, ~60 frames should be
        // plenty for a ball at y=1.5 with radius 0.5 to hit a floor of
        // half-height 0.1 at y=0.
        let mut seen_enter = false;
        for _ in 0..120 {
            app.update();
            for ev in collision_events(&app) {
                if matches!(ev.kind, CollisionEventKind2D::Enter)
                    && (ev.entity_a == ball || ev.entity_b == ball)
                    && (ev.entity_a == floor || ev.entity_b == floor)
                {
                    assert!(
                        !ev.contact_points.is_empty(),
                        "Enter event must carry at least one contact point"
                    );
                    seen_enter = true;
                    break;
                }
            }
            if seen_enter {
                break;
            }
        }
        assert!(seen_enter, "ball must Enter contact with floor");
    }

    #[test]
    fn collision_stay_event_fires_each_tick_while_in_contact() {
        let (mut app, _ball, _floor) = make_ball_on_floor(1.5);
        for _ in 0..120 {
            app.update();
            if collision_events(&app)
                .iter()
                .any(|e| matches!(e.kind, CollisionEventKind2D::Enter))
            {
                break;
            }
        }
        // Now the ball should be in contact; the next few ticks should produce
        // Stay events.
        let mut stay_count = 0;
        for _ in 0..5 {
            app.update();
            stay_count += collision_events(&app)
                .iter()
                .filter(|e| matches!(e.kind, CollisionEventKind2D::Stay))
                .count();
        }
        assert!(
            stay_count >= 3,
            "Stay events should fire each tick while in contact; got {}",
            stay_count
        );
    }

    #[test]
    fn collision_exit_event_fires_when_bodies_separate() {
        let (mut app, ball, _floor) = make_ball_on_floor(1.5);
        for _ in 0..120 {
            app.update();
            if collision_events(&app)
                .iter()
                .any(|e| matches!(e.kind, CollisionEventKind2D::Enter))
            {
                break;
            }
        }
        // Yeet the ball straight up.
        app.world
            .resource_mut::<ForceBuffer2D>()
            .add_impulse(ball, Vec2::new(0.0, 50.0));
        let mut seen_exit = false;
        for _ in 0..60 {
            app.update();
            if collision_events(&app)
                .iter()
                .any(|e| matches!(e.kind, CollisionEventKind2D::Exit))
            {
                seen_exit = true;
                break;
            }
        }
        assert!(seen_exit, "ball must Exit contact after impulse");
    }

    #[test]
    fn trigger_enter_event_fires_when_overlap_starts() {
        let mut app = make_app();
        // Static sensor at origin.
        let sensor = app.world.spawn();
        app.world.insert(
            sensor,
            Rigidbody2D {
                body_type: BodyType::Static,
                ..Default::default()
            },
        );
        app.world.insert(sensor, Collider2D::circle(1.0));
        app.world.insert(
            sensor,
            crate::components::ColliderProps2D {
                is_trigger: true,
                ..Default::default()
            },
        );
        app.world.insert(sensor, local(Vec2::ZERO));
        app.world.insert(sensor, global(Vec2::ZERO));

        // Dynamic ball above, falling into the sensor.
        let ball = app.world.spawn();
        app.world.insert(ball, Rigidbody2D::default());
        app.world.insert(ball, Collider2D::circle(0.2));
        app.world.insert(ball, local(Vec2::new(0.0, 1.5)));
        app.world.insert(ball, global(Vec2::new(0.0, 1.5)));

        let mut seen = false;
        for _ in 0..120 {
            app.update();
            if trigger_events(&app).iter().any(|e| {
                matches!(e.kind, TriggerEventKind2D::Enter)
                    && (e.entity_a == ball || e.entity_b == ball)
            }) {
                seen = true;
                break;
            }
        }
        assert!(seen, "trigger Enter must fire when ball enters sensor");
    }

    #[test]
    fn despawn_emits_exit_event_for_active_pair() {
        let (mut app, ball, _floor) = make_ball_on_floor(1.5);
        for _ in 0..120 {
            app.update();
            if collision_events(&app)
                .iter()
                .any(|e| matches!(e.kind, CollisionEventKind2D::Enter))
            {
                break;
            }
        }
        // Despawn the ball mid-contact.
        app.world.despawn(ball);
        let mut seen_exit = false;
        for _ in 0..3 {
            app.update();
            if collision_events(&app)
                .iter()
                .any(|e| matches!(e.kind, CollisionEventKind2D::Exit))
            {
                seen_exit = true;
                break;
            }
        }
        assert!(seen_exit, "despawn must trigger synthetic Exit event");
    }

    #[test]
    fn drain_collision_events_returns_pending_then_empties() {
        let (mut app, _ball, _floor) = make_ball_on_floor(1.5);
        for _ in 0..120 {
            app.update();
            // Just need to make sure SOMETHING happens.
        }
        // After app.update() runs publish_2d, the world's pending buffers are
        // already drained. Confirm:
        let drained = {
            let worlds = app.world.resource_mut::<PhysicsWorlds2D>();
            worlds
                .get_mut(World2DId(0))
                .unwrap()
                .drain_collision_events()
        };
        assert!(
            drained.is_empty(),
            "drain after publish should be empty (events flowed to EventWriter)"
        );
    }

    #[test]
    fn events_isolated_per_world() {
        let mut app = make_app();
        app.world
            .resource_mut::<PhysicsWorlds2D>()
            .get_or_default(World2DId(1));

        fn spawn_pair(app: &mut App, world: World2DId) -> (Entity, Entity) {
            let floor = app.world.spawn();
            app.world.insert(
                floor,
                Rigidbody2D {
                    body_type: BodyType::Static,
                    world,
                    ..Default::default()
                },
            );
            app.world
                .insert(floor, Collider2D::rect(Vec2::new(10.0, 0.1)));
            app.world.insert(floor, local(Vec2::ZERO));
            app.world.insert(floor, global(Vec2::ZERO));
            let ball = app.world.spawn();
            app.world.insert(
                ball,
                Rigidbody2D {
                    world,
                    ..Default::default()
                },
            );
            app.world.insert(ball, Collider2D::circle(0.5));
            app.world.insert(ball, local(Vec2::new(0.0, 1.5)));
            app.world.insert(ball, global(Vec2::new(0.0, 1.5)));
            (ball, floor)
        }
        let (ball0, _floor0) = spawn_pair(&mut app, World2DId(0));
        let (ball1, _floor1) = spawn_pair(&mut app, World2DId(1));

        // Accumulate Enter events across ticks — the EventReader queue swaps
        // every frame, so a one-shot read at the end would miss earlier Enters.
        let mut world0_enters = 0;
        let mut world1_enters = 0;
        for _ in 0..120 {
            app.update();
            for ev in collision_events(&app) {
                if !matches!(ev.kind, CollisionEventKind2D::Enter) {
                    continue;
                }
                if ev.entity_a == ball0 || ev.entity_b == ball0 {
                    world0_enters += 1;
                }
                if ev.entity_a == ball1 || ev.entity_b == ball1 {
                    world1_enters += 1;
                }
            }
        }
        assert!(
            world0_enters > 0,
            "world 0 should produce an Enter for its ball"
        );
        assert!(
            world1_enters > 0,
            "world 1 should produce an Enter for its ball"
        );
    }

    #[test]
    fn trigger_on_disabled_pair_does_not_fire() {
        let mut app = make_app();
        // Disable collision between layer 1 and layer 2.
        app.world.resource_mut::<CollisionMatrix2D>().disable(1, 2);

        // Sensor on layer 1.
        let sensor = app.world.spawn();
        app.world.insert(
            sensor,
            Rigidbody2D {
                body_type: BodyType::Static,
                ..Default::default()
            },
        );
        app.world.insert(sensor, Collider2D::circle(1.0));
        app.world.insert(
            sensor,
            crate::components::ColliderProps2D {
                is_trigger: true,
                ..Default::default()
            },
        );
        app.world.insert(sensor, Layers2D::single(1));
        app.world.insert(sensor, local(Vec2::ZERO));
        app.world.insert(sensor, global(Vec2::ZERO));

        // Ball on layer 2 — should NOT trigger.
        let ball = app.world.spawn();
        app.world.insert(ball, Rigidbody2D::default());
        app.world.insert(ball, Collider2D::circle(0.2));
        app.world.insert(ball, Layers2D::single(2));
        app.world.insert(ball, local(Vec2::new(0.0, 1.5)));
        app.world.insert(ball, global(Vec2::new(0.0, 1.5)));

        for _ in 0..120 {
            app.update();
        }
        let evs = trigger_events(&app);
        let crossed = evs.iter().any(|e| {
            (e.entity_a == ball || e.entity_b == ball)
                && (e.entity_a == sensor || e.entity_b == sensor)
        });
        assert!(
            !crossed,
            "trigger between layers 1 and 2 (matrix disabled) must NOT fire"
        );
    }

    #[test]
    fn event_pair_ordering_is_deterministic() {
        let (mut app, ball, floor) = make_ball_on_floor(1.5);
        let mut found = None;
        for _ in 0..120 {
            app.update();
            for ev in collision_events(&app) {
                if matches!(ev.kind, CollisionEventKind2D::Enter)
                    && (ev.entity_a == ball || ev.entity_b == ball)
                    && (ev.entity_a == floor || ev.entity_b == floor)
                {
                    found = Some(ev);
                    break;
                }
            }
            if found.is_some() {
                break;
            }
        }
        let ev = found.expect("must see Enter event");
        // Canonical: smaller entity index first.
        assert!(
            ev.entity_a.index() <= ev.entity_b.index()
                || (ev.entity_a.index() == ev.entity_b.index()
                    && ev.entity_a.generation() <= ev.entity_b.generation()),
            "entity_a should be the canonical-smaller entity; got a={:?}, b={:?}",
            ev.entity_a,
            ev.entity_b
        );
    }

    // ---------------------------------------------------------------------
    // Slice B1 — Queries
    // ---------------------------------------------------------------------

    #[test]
    fn raycast_hits_closest_collider() {
        let mut app = make_app();
        // Three static boxes along +X at x=1, 3, 5 (half-extent 0.5 so first
        // hit is at x=0.5).
        for x in [1.0_f32, 3.0, 5.0] {
            let e = app.world.spawn();
            app.world.insert(
                e,
                Rigidbody2D {
                    body_type: BodyType::Static,
                    ..Default::default()
                },
            );
            app.world.insert(e, Collider2D::rect(Vec2::splat(0.5)));
            app.world.insert(e, local(Vec2::new(x, 0.0)));
            app.world.insert(e, global(Vec2::new(x, 0.0)));
        }
        app.update();

        let hit = app
            .physics2d_raycast(
                World2DId(0),
                Vec2::ZERO,
                Vec2::X,
                100.0,
                PhysicsQuery2D::default(),
            )
            .expect("raycast should hit the closest box");
        assert!(
            (hit.distance - 0.5).abs() < 0.05,
            "closest hit at ~0.5, got distance {}",
            hit.distance
        );
    }

    #[test]
    fn raycast_misses_when_no_collider() {
        let mut app = make_app();
        app.update();
        let hit = app.physics2d_raycast(
            World2DId(0),
            Vec2::ZERO,
            Vec2::X,
            100.0,
            PhysicsQuery2D::default(),
        );
        assert!(hit.is_none(), "raycast in empty world should return None");
    }

    #[test]
    fn raycast_respects_max_distance() {
        let mut app = make_app();
        let e = app.world.spawn();
        app.world.insert(
            e,
            Rigidbody2D {
                body_type: BodyType::Static,
                ..Default::default()
            },
        );
        app.world.insert(e, Collider2D::rect(Vec2::splat(0.5)));
        app.world.insert(e, local(Vec2::new(3.0, 0.0)));
        app.world.insert(e, global(Vec2::new(3.0, 0.0)));
        app.update();

        let hit = app.physics2d_raycast(
            World2DId(0),
            Vec2::ZERO,
            Vec2::X,
            0.5,
            PhysicsQuery2D::default(),
        );
        assert!(
            hit.is_none(),
            "raycast with max_distance < target should miss"
        );
    }

    #[test]
    fn raycast_all_returns_multiple_hits_sorted_by_distance() {
        let mut app = make_app();
        for x in [1.0_f32, 3.0, 5.0] {
            let e = app.world.spawn();
            app.world.insert(
                e,
                Rigidbody2D {
                    body_type: BodyType::Static,
                    ..Default::default()
                },
            );
            app.world.insert(e, Collider2D::rect(Vec2::splat(0.2)));
            app.world.insert(e, local(Vec2::new(x, 0.0)));
            app.world.insert(e, global(Vec2::new(x, 0.0)));
        }
        app.update();
        let hits = app.physics2d_raycast_all(
            World2DId(0),
            Vec2::ZERO,
            Vec2::X,
            100.0,
            PhysicsQuery2D::default(),
        );
        assert_eq!(hits.len(), 3, "should hit all three boxes");
        assert!(hits[0].distance < hits[1].distance);
        assert!(hits[1].distance < hits[2].distance);
    }

    #[test]
    fn raycast_ignore_entity_skips_self() {
        let mut app = make_app();
        let inner = app.world.spawn();
        app.world.insert(
            inner,
            Rigidbody2D {
                body_type: BodyType::Static,
                ..Default::default()
            },
        );
        app.world.insert(inner, Collider2D::rect(Vec2::splat(0.5)));
        app.world.insert(inner, local(Vec2::ZERO));
        app.world.insert(inner, global(Vec2::ZERO));
        let outer = app.world.spawn();
        app.world.insert(
            outer,
            Rigidbody2D {
                body_type: BodyType::Static,
                ..Default::default()
            },
        );
        app.world.insert(outer, Collider2D::rect(Vec2::splat(0.5)));
        app.world.insert(outer, local(Vec2::new(3.0, 0.0)));
        app.world.insert(outer, global(Vec2::new(3.0, 0.0)));
        app.update();

        let hit = app
            .physics2d_raycast(
                World2DId(0),
                Vec2::ZERO,
                Vec2::X,
                100.0,
                PhysicsQuery2D {
                    ignore: Some(inner),
                    ..Default::default()
                },
            )
            .expect("should hit the outer box");
        assert_eq!(hit.entity, outer);
    }

    #[test]
    fn shapecast_circle_finds_first_obstacle() {
        let mut app = make_app();
        let e = app.world.spawn();
        app.world.insert(
            e,
            Rigidbody2D {
                body_type: BodyType::Static,
                ..Default::default()
            },
        );
        app.world.insert(e, Collider2D::rect(Vec2::splat(0.5)));
        app.world.insert(e, local(Vec2::new(3.0, 0.0)));
        app.world.insert(e, global(Vec2::new(3.0, 0.0)));
        app.update();

        let hit = app.physics2d_shapecast(
            World2DId(0),
            QueryShape2D::Circle { radius: 0.5 },
            Vec2::ZERO,
            0.0,
            Vec2::X,
            100.0,
            PhysicsQuery2D::default(),
        );
        let hit = hit.expect("shapecast should hit");
        assert_eq!(hit.entity, e);
        // Circle of r=0.5 from origin moving +X meets a box at x=3 with half-extent 0.5
        // → first touch at distance ≈ 3 - 0.5 - 0.5 = 2.0
        assert!(
            (hit.distance - 2.0).abs() < 0.1,
            "expected distance ≈ 2.0, got {}",
            hit.distance
        );
    }

    #[test]
    fn overlap_circle_finds_overlapping_bodies() {
        let mut app = make_app();
        // Three static balls near origin.
        let mut entities = Vec::new();
        for offset in [Vec2::ZERO, Vec2::new(0.3, 0.0), Vec2::new(0.0, 0.3)] {
            let e = app.world.spawn();
            app.world.insert(
                e,
                Rigidbody2D {
                    body_type: BodyType::Static,
                    ..Default::default()
                },
            );
            app.world.insert(e, Collider2D::circle(0.1));
            app.world.insert(e, local(offset));
            app.world.insert(e, global(offset));
            entities.push(e);
        }
        // Place a far-away ball as a non-hit.
        let far = app.world.spawn();
        app.world.insert(
            far,
            Rigidbody2D {
                body_type: BodyType::Static,
                ..Default::default()
            },
        );
        app.world.insert(far, Collider2D::circle(0.1));
        app.world.insert(far, local(Vec2::new(10.0, 0.0)));
        app.world.insert(far, global(Vec2::new(10.0, 0.0)));
        app.update();

        let hits =
            app.physics2d_overlap_circle(World2DId(0), Vec2::ZERO, 1.0, PhysicsQuery2D::default());
        assert_eq!(
            hits.len(),
            3,
            "should find 3 overlapping bodies within radius 1"
        );
        let entity_ids: hashbrown::HashSet<Entity> = hits.iter().map(|h| h.entity).collect();
        for e in &entities {
            assert!(entity_ids.contains(e), "missing entity {:?}", e);
        }
    }

    #[test]
    fn point_inside_returns_only_overlapping_collider() {
        let mut app = make_app();
        let inner = app.world.spawn();
        app.world.insert(
            inner,
            Rigidbody2D {
                body_type: BodyType::Static,
                ..Default::default()
            },
        );
        app.world.insert(inner, Collider2D::circle(1.0));
        app.world.insert(inner, local(Vec2::ZERO));
        app.world.insert(inner, global(Vec2::ZERO));
        let outer = app.world.spawn();
        app.world.insert(
            outer,
            Rigidbody2D {
                body_type: BodyType::Static,
                ..Default::default()
            },
        );
        app.world.insert(outer, Collider2D::circle(1.0));
        app.world.insert(outer, local(Vec2::new(10.0, 0.0)));
        app.world.insert(outer, global(Vec2::new(10.0, 0.0)));
        app.update();

        let hits = app.physics2d_point_inside(
            World2DId(0),
            Vec2::new(0.5, 0.5),
            PhysicsQuery2D::default(),
        );
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].entity, inner);
    }

    #[test]
    fn point_inside_excludes_sensors_in_ignore_mode() {
        let mut app = make_app();
        let sensor = app.world.spawn();
        app.world.insert(
            sensor,
            Rigidbody2D {
                body_type: BodyType::Static,
                ..Default::default()
            },
        );
        app.world.insert(sensor, Collider2D::circle(1.0));
        app.world.insert(
            sensor,
            crate::components::ColliderProps2D {
                is_trigger: true,
                ..Default::default()
            },
        );
        app.world.insert(sensor, local(Vec2::ZERO));
        app.world.insert(sensor, global(Vec2::ZERO));
        app.update();

        let hits_ignore = app.physics2d_point_inside(
            World2DId(0),
            Vec2::ZERO,
            PhysicsQuery2D {
                trigger_mode: crate::queries::QueryTriggerMode2D::Ignore,
                ..Default::default()
            },
        );
        assert!(
            hits_ignore.is_empty(),
            "trigger_mode = Ignore must exclude sensors"
        );

        let hits_collide = app.physics2d_point_inside(
            World2DId(0),
            Vec2::ZERO,
            PhysicsQuery2D {
                trigger_mode: crate::queries::QueryTriggerMode2D::Collide,
                ..Default::default()
            },
        );
        assert_eq!(
            hits_collide.len(),
            1,
            "trigger_mode = Collide must include sensors"
        );
    }

    // ---------------------------------------------------------------------
    // Slice B1 — Layers
    // ---------------------------------------------------------------------

    #[test]
    fn bodies_on_disabled_pair_do_not_collide() {
        let mut app = make_app();
        app.world.resource_mut::<CollisionMatrix2D>().disable(1, 2);

        // Two dynamic balls falling onto floor; layers chosen so they don't
        // collide with each other but BOTH collide with the floor (layer 0).
        let floor = app.world.spawn();
        app.world.insert(
            floor,
            Rigidbody2D {
                body_type: BodyType::Static,
                ..Default::default()
            },
        );
        app.world
            .insert(floor, Collider2D::rect(Vec2::new(10.0, 0.1)));
        app.world.insert(floor, Layers2D::single(0));
        app.world.insert(floor, local(Vec2::ZERO));
        app.world.insert(floor, global(Vec2::ZERO));

        // Ball A on layer 1, ball B on layer 2, both colliding with layer 0.
        let ball_a = app.world.spawn();
        app.world.insert(ball_a, Rigidbody2D::default());
        app.world.insert(ball_a, Collider2D::circle(0.5));
        app.world.insert(ball_a, Layers2D::single(1));
        app.world.insert(ball_a, local(Vec2::new(-0.1, 2.0)));
        app.world.insert(ball_a, global(Vec2::new(-0.1, 2.0)));

        let ball_b = app.world.spawn();
        app.world.insert(ball_b, Rigidbody2D::default());
        app.world.insert(ball_b, Collider2D::circle(0.5));
        app.world.insert(ball_b, Layers2D::single(2));
        app.world.insert(ball_b, local(Vec2::new(0.1, 2.0)));
        app.world.insert(ball_b, global(Vec2::new(0.1, 2.0)));

        for _ in 0..120 {
            app.update();
        }
        let evs = collision_events(&app);
        // Two balls share x near zero; if layer filtering disabled their pair,
        // there should be NO event where a == ball_a and b == ball_b.
        let a_b_collided = evs.iter().any(|e| {
            (e.entity_a == ball_a && e.entity_b == ball_b)
                || (e.entity_a == ball_b && e.entity_b == ball_a)
        });
        assert!(
            !a_b_collided,
            "balls on disabled layers (1, 2) must not produce a collision event"
        );

        // Both must still have collided with the floor (layer 0 vs 1 and 0 vs 2
        // are still enabled).
        let a_floor = evs.iter().any(|e| {
            (e.entity_a == ball_a || e.entity_b == ball_a)
                && (e.entity_a == floor || e.entity_b == floor)
        });
        let b_floor = evs.iter().any(|e| {
            (e.entity_a == ball_b || e.entity_b == ball_b)
                && (e.entity_a == floor || e.entity_b == floor)
        });
        assert!(a_floor, "ball A must still collide with floor");
        assert!(b_floor, "ball B must still collide with floor");
    }

    #[test]
    fn query_layer_filter_excludes_wrong_layer() {
        let mut app = make_app();
        // Two boxes at x=1 and x=2, on layer 1 and layer 2 respectively.
        let on_one = app.world.spawn();
        app.world.insert(
            on_one,
            Rigidbody2D {
                body_type: BodyType::Static,
                ..Default::default()
            },
        );
        app.world.insert(on_one, Collider2D::rect(Vec2::splat(0.2)));
        app.world.insert(on_one, Layers2D::single(1));
        app.world.insert(on_one, local(Vec2::new(1.0, 0.0)));
        app.world.insert(on_one, global(Vec2::new(1.0, 0.0)));

        let on_two = app.world.spawn();
        app.world.insert(
            on_two,
            Rigidbody2D {
                body_type: BodyType::Static,
                ..Default::default()
            },
        );
        app.world.insert(on_two, Collider2D::rect(Vec2::splat(0.2)));
        app.world.insert(on_two, Layers2D::single(2));
        app.world.insert(on_two, local(Vec2::new(2.0, 0.0)));
        app.world.insert(on_two, global(Vec2::new(2.0, 0.0)));
        app.update();

        // Query that only hits layer 2 (mask 0b100).
        let hit = app
            .physics2d_raycast(
                World2DId(0),
                Vec2::ZERO,
                Vec2::X,
                100.0,
                PhysicsQuery2D {
                    layers: Some(0b100),
                    ..Default::default()
                },
            )
            .expect("should hit layer-2 box");
        assert_eq!(
            hit.entity, on_two,
            "raycast with layer mask 0b100 must hit only on_two, not on_one"
        );
    }

    #[test]
    fn layers2d_node_round_trip() {
        use acacia_node::{load_node, save_node, to_toml_string, NodeComponentRegistry};
        use uuid::Uuid;

        let mut app = make_app();
        let entity = app.world.spawn();
        app.world.assign_id(entity);
        app.world.add_component(entity, NodeDimension::D2);
        app.world
            .add_component(entity, LocalTransform2D::identity());
        app.world.add_component(entity, Layers2D::from_bits(6));

        let registry = app
            .world
            .remove_resource::<NodeComponentRegistry>()
            .unwrap();
        let node_file = save_node(
            &app.world,
            &registry,
            Uuid::new_v4(),
            "LayersNode",
            &[entity],
        )
        .expect("save");
        let toml = to_toml_string(&node_file).expect("serialize");

        let mut loaded_app = make_app();
        let loaded_registry = loaded_app
            .world
            .remove_resource::<NodeComponentRegistry>()
            .unwrap();
        let load = load_node(&mut loaded_app.world, &loaded_registry, &toml).expect("load");
        let loaded = load.root_entities[0];
        let layers = loaded_app
            .world
            .get_component::<Layers2D>(loaded)
            .expect("Layers2D should be on loaded entity");
        assert_eq!(layers.bits, 6);
    }

    // -------------------------------------------------------------------
    // Collision-matrix wiring (authored matrix -> runtime filtering)
    // -------------------------------------------------------------------

    /// Spawn a dynamic body with a circle collider on `layer`, near the origin.
    /// Two such bodies on top of each other contact unless their layer pair is
    /// disabled in the matrix.
    fn spawn_layered_body_2d(app: &mut App, pos: Vec2, layer: u8) -> Entity {
        let e = app.world.spawn();
        app.world.insert(
            e,
            Rigidbody2D {
                gravity_scale: 0.0,
                ..Default::default()
            },
        );
        app.world.insert(e, Collider2D::circle(0.5));
        app.world.insert(e, Layers2D::single(layer));
        app.world.insert(e, local(pos));
        app.world.insert(e, global(pos));
        e
    }

    fn pair_in_collision_events_2d(app: &App, a: Entity, b: Entity) -> bool {
        collision_events(app).iter().any(|ev| {
            (ev.entity_a == a && ev.entity_b == b) || (ev.entity_a == b && ev.entity_b == a)
        })
    }

    #[test]
    fn apply_collision_matrix_2d_system_copies_bridge_into_runtime_matrix() {
        use acacia_ecs::tags::CollisionMatrices;
        let mut app = make_app();
        let mut bridge = CollisionMatrices::default();
        bridge.matrix_2d[1] = u32::MAX & !(1 << 2);
        bridge.matrix_2d[2] = u32::MAX & !(1 << 1);
        app.world.insert_resource(bridge);

        app.update();

        let matrix = app.world.resource::<CollisionMatrix2D>();
        assert!(!matrix.can_collide(1, 2), "(1,2) must be disabled");
        assert!(matrix.can_collide(0, 3), "untouched pairs still collide");
    }

    #[test]
    fn disabled_layer_pair_produces_no_contact_2d() {
        use acacia_ecs::tags::CollisionMatrices;
        let mut app = make_app();
        let mut bridge = CollisionMatrices::default();
        bridge.matrix_2d[1] = u32::MAX & !(1 << 2);
        bridge.matrix_2d[2] = u32::MAX & !(1 << 1);
        app.world.insert_resource(bridge);

        let a = spawn_layered_body_2d(&mut app, Vec2::ZERO, 1);
        let b = spawn_layered_body_2d(&mut app, Vec2::new(0.1, 0.0), 2);

        let mut contacted = false;
        for _ in 0..30 {
            app.update();
            if pair_in_collision_events_2d(&app, a, b) {
                contacted = true;
            }
        }
        assert!(
            !contacted,
            "2D bodies on a disabled layer pair must not register contact"
        );
    }

    #[test]
    fn enabled_layer_pair_produces_contact_2d() {
        use acacia_ecs::tags::CollisionMatrices;
        let mut app = make_app();
        app.world.insert_resource(CollisionMatrices::default());

        let a = spawn_layered_body_2d(&mut app, Vec2::ZERO, 1);
        let b = spawn_layered_body_2d(&mut app, Vec2::new(0.1, 0.0), 2);

        let mut contacted = false;
        for _ in 0..30 {
            app.update();
            if pair_in_collision_events_2d(&app, a, b) {
                contacted = true;
                break;
            }
        }
        assert!(
            contacted,
            "2D bodies on an enabled layer pair must register contact"
        );
    }

    #[test]
    fn absent_bridge_keeps_default_all_collide_2d() {
        // No CollisionMatrices resource -> runtime matrix stays all-collide.
        let mut app = make_app();
        let a = spawn_layered_body_2d(&mut app, Vec2::ZERO, 1);
        let b = spawn_layered_body_2d(&mut app, Vec2::new(0.1, 0.0), 2);

        let mut contacted = false;
        for _ in 0..30 {
            app.update();
            if pair_in_collision_events_2d(&app, a, b) {
                contacted = true;
                break;
            }
        }
        assert!(
            contacted,
            "with no authored matrix, 2D layers must collide as before"
        );
    }

    #[test]
    fn exclusive_simulate_applies_authored_matrix_2d() {
        use crate::resources::SimulationMode;
        use acacia_ecs::tags::CollisionMatrices;

        let mut app = make_app();
        app.world.resource_mut::<Physics2DConfig>().simulation_mode = SimulationMode::Script;
        let mut bridge = CollisionMatrices::default();
        bridge.matrix_2d[1] = u32::MAX & !(1 << 2);
        bridge.matrix_2d[2] = u32::MAX & !(1 << 1);
        app.world.insert_resource(bridge);

        spawn_layered_body_2d(&mut app, Vec2::ZERO, 1);
        spawn_layered_body_2d(&mut app, Vec2::new(0.1, 0.0), 2);

        // The exclusive simulate path must pull the bridge into the runtime
        // matrix before building colliders.
        app.physics2d_simulate(0.016);

        let matrix = app.world.resource::<CollisionMatrix2D>();
        assert!(
            !matrix.can_collide(1, 2),
            "exclusive path must apply the authored matrix"
        );
    }

    // Silence unused-import warnings for the trait-imported-for-tests pattern.
    #[allow(dead_code)]
    fn _ext_compile_check(app: &mut App, _: PhysicsHit2D, _: OverlapHit2D) {
        let _ = app.physics2d_raycast(
            World2DId(0),
            Vec2::ZERO,
            Vec2::X,
            1.0,
            PhysicsQuery2D::default(),
        );
    }
}
