//! The rigidbody entry points against the body behind them: what they do before
//! a sync builds it, and on entities that have no rigidbody.

use acacia_core::{Entity, Vector2};
use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_physics2d::components::WorldId2D;
use acacia_physics2d::resources::{ForceBuffer2D, PhysicsWorlds2D};
use acacia_physics2d::{PhysicsBackend2D, Rigidbody2D};
use acacia_physics2d_ffi::ffi_types::FfiRigidbody2D;
use acacia_physics2d_ffi::rigidbody::{
    acacia_rigidbody2d_add_force, acacia_rigidbody2d_add_force_at_point, acacia_rigidbody2d_add_impulse,
    acacia_rigidbody2d_add_impulse_at_point, acacia_rigidbody2d_add_torque, acacia_rigidbody2d_add_torque_impulse,
    acacia_rigidbody2d_get, acacia_rigidbody2d_get_angular_velocity, acacia_rigidbody2d_get_linear_velocity,
    acacia_rigidbody2d_set, acacia_rigidbody2d_set_angular_velocity, acacia_rigidbody2d_set_linear_velocity,
    acacia_rigidbody2d_wake_up,
};
use acacia_physics2d_ffi::types::rigidbody_to_ffi;
use acacia_physics2d_rapier::RapierBackend2D;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, clear_commands, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
    take_commands,
};
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode};

fn setup_world() -> World {
    exit_deferred();
    end_script_overlay();
    clear_commands();
    let mut world = World::new();
    world.register_component::<Rigidbody2D>("Rigidbody2D");
    world.insert_resource(ForceBuffer2D::default());
    world.insert_resource(PhysicsWorlds2D::from_backend_factory(
        std::sync::Arc::new(|_gravity: Vector2| -> Box<dyn PhysicsBackend2D> { Box::new(RapierBackend2D::new()) }),
        Vector2::ZERO,
    ));
    world
}

fn spawn_rigidbody(world: &mut World) -> FfiEntity {
    let entity = world.spawn();
    world.add_component(entity, Rigidbody2D::default());
    entity.into()
}

/// Build the entity's body in the world its component names, as a sync does.
fn build_body(world: &mut World, entity: FfiEntity) {
    let entity = Entity::from(entity);
    let rigidbody = *world.get_component::<Rigidbody2D>(entity).unwrap();
    world
        .resource_mut::<PhysicsWorlds2D>()
        .get_or_default(WorldId2D(rigidbody.world_id()))
        .sync_entity(entity, &rigidbody, Vector2::ZERO, 0.0, None);
}

fn body_velocity(world: &World, id: u32, entity: FfiEntity) -> (Option<Vector2>, Option<f32>) {
    let entity = Entity::from(entity);
    let worlds = world.resource::<PhysicsWorlds2D>();
    let physics = worlds.get(WorldId2D(id)).expect("the physics world exists");
    assert!(physics.has_body(entity), "the body was built");
    (physics.linear_velocity(entity), physics.angular_velocity(entity))
}

fn velocity(entity: FfiEntity) -> (Vector2, f32) {
    let (mut linear, mut angular) = (
        FfiVec2 {
            x: f32::NAN,
            y: f32::NAN,
        },
        f32::NAN,
    );
    assert_eq!(
        acacia_rigidbody2d_get_linear_velocity(entity, Out::from(&mut linear)),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_rigidbody2d_get_angular_velocity(entity, Out::from(&mut angular)),
        StatusCode::Ok
    );
    (linear.into(), angular)
}

fn set_velocity(entity: FfiEntity, linear: Vector2, angular: f32) {
    assert_eq!(
        acacia_rigidbody2d_set_linear_velocity(entity, Some(&linear.into())),
        StatusCode::Ok
    );
    assert_eq!(acacia_rigidbody2d_set_angular_velocity(entity, angular), StatusCode::Ok);
}

fn move_to_world(entity: FfiEntity, id: u32) {
    let mut data = rigidbody_to_ffi(Rigidbody2D::default());
    data.world_id = id;
    assert_eq!(acacia_rigidbody2d_set(entity, Some(&data)), StatusCode::Ok);
}

/// Calls every rigidbody export on `entity`, by name.
fn call_every_export(entity: FfiEntity) -> Vec<(&'static str, StatusCode)> {
    let vector = FfiVec2 { x: 1.0, y: 2.0 };
    let mut data = rigidbody_to_ffi(Rigidbody2D::default());
    let (mut linear, mut angular) = (vector, 0.0);
    vec![
        ("get", acacia_rigidbody2d_get(entity, Out::from(&mut data))),
        (
            "set",
            acacia_rigidbody2d_set(entity, Some(&rigidbody_to_ffi(Rigidbody2D::default()))),
        ),
        (
            "get_linear_velocity",
            acacia_rigidbody2d_get_linear_velocity(entity, Out::from(&mut linear)),
        ),
        (
            "set_linear_velocity",
            acacia_rigidbody2d_set_linear_velocity(entity, Some(&vector)),
        ),
        (
            "get_angular_velocity",
            acacia_rigidbody2d_get_angular_velocity(entity, Out::from(&mut angular)),
        ),
        (
            "set_angular_velocity",
            acacia_rigidbody2d_set_angular_velocity(entity, 1.0),
        ),
        ("wake_up", acacia_rigidbody2d_wake_up(entity)),
        ("add_force", acacia_rigidbody2d_add_force(entity, Some(&vector))),
        ("add_impulse", acacia_rigidbody2d_add_impulse(entity, Some(&vector))),
        ("add_torque", acacia_rigidbody2d_add_torque(entity, 1.0)),
        ("add_torque_impulse", acacia_rigidbody2d_add_torque_impulse(entity, 1.0)),
        (
            "add_force_at_point",
            acacia_rigidbody2d_add_force_at_point(entity, Some(&vector), Some(&vector)),
        ),
        (
            "add_impulse_at_point",
            acacia_rigidbody2d_add_impulse_at_point(entity, Some(&vector), Some(&vector)),
        ),
    ]
}

fn assert_every_export_fails(entity: FfiEntity, expected: StatusCode, error: &str) {
    for (name, status) in call_every_export(entity) {
        assert_eq!(status, expected, "acacia_rigidbody2d_{name}");
    }
    assert_eq!(peek_last_error(), error);
}

#[test]
fn every_export_fails_on_an_entity_without_a_rigidbody() {
    let mut world = setup_world();
    let bare = FfiEntity::from(world.spawn());
    let gone = spawn_rigidbody(&mut world);
    world.despawn(Entity::from(gone));
    enter_world(&mut world, |scope| {
        assert_every_export_fails(bare, StatusCode::ComponentNotFound, "entity has no Rigidbody2D");
        assert_every_export_fails(gone, StatusCode::EntityDead, "entity is not alive");

        enter_deferred();
        begin_script_overlay();
        assert_every_export_fails(bare, StatusCode::ComponentNotFound, "entity has no Rigidbody2D");
        assert_every_export_fails(gone, StatusCode::EntityDead, "entity is not alive");
        end_script_overlay();
        exit_deferred();
        assert!(take_commands().is_empty(), "a failed write must not be queued");

        scope.with_mut(|world| {
            assert!(world.get_component::<Rigidbody2D>(Entity::from(bare)).is_none());
            assert!(world.resource::<ForceBuffer2D>().is_empty());
        });
    })
    .expect("no world is bound");
}

#[test]
fn body_and_force_exports_fail_without_the_physics_resources() {
    let mut world = World::new();
    world.register_component::<Rigidbody2D>("Rigidbody2D");
    let entity = spawn_rigidbody(&mut world);
    enter_world(&mut world, |_| {
        for (name, status) in call_every_export(entity) {
            let expected = if matches!(name, "get" | "set") {
                StatusCode::Ok
            } else {
                StatusCode::InternalError
            };
            assert_eq!(status, expected, "acacia_rigidbody2d_{name}");
        }
        assert_eq!(peek_last_error(), "ForceBuffer2D resource not found");
    })
    .expect("no world is bound");
}

#[test]
fn a_velocity_set_before_the_body_is_built_reads_back_and_starts_the_body() {
    let mut world = setup_world();
    let entity = spawn_rigidbody(&mut world);
    enter_world(&mut world, |scope| {
        assert_eq!(velocity(entity), (Vector2::ZERO, 0.0), "nothing was set");
        set_velocity(entity, Vector2::new(3.0, -4.0), 1.5);
        assert_eq!(acacia_rigidbody2d_wake_up(entity), StatusCode::Ok);
        assert_eq!(velocity(entity), (Vector2::new(3.0, -4.0), 1.5));

        scope.with_mut(|world| {
            build_body(world, entity);
            assert_eq!(
                body_velocity(world, 0, entity),
                (Some(Vector2::new(3.0, -4.0)), Some(1.5))
            );
        });
        assert_eq!(velocity(entity), (Vector2::new(3.0, -4.0), 1.5));
    })
    .expect("no world is bound");
}

#[test]
fn a_velocity_set_by_a_worker_before_the_body_is_built_starts_the_body() {
    let mut world = setup_world();
    let entity = spawn_rigidbody(&mut world);
    enter_world(&mut world, |scope| {
        enter_deferred();
        begin_script_overlay();
        assert_eq!(velocity(entity), (Vector2::ZERO, 0.0), "nothing was set");
        set_velocity(entity, Vector2::new(3.0, -4.0), 1.5);
        assert_eq!(acacia_rigidbody2d_wake_up(entity), StatusCode::Ok);
        assert_eq!(
            velocity(entity),
            (Vector2::new(3.0, -4.0), 1.5),
            "the script sees its write"
        );
        end_script_overlay();

        begin_script_overlay();
        assert_eq!(velocity(entity), (Vector2::ZERO, 0.0), "another script does not");
        end_script_overlay();
        exit_deferred();

        scope.with_mut(|world| {
            assert_eq!(flush_core_commands(world), StatusCode::Ok);
        });
        assert_eq!(velocity(entity), (Vector2::new(3.0, -4.0), 1.5));
        scope.with_mut(|world| {
            build_body(world, entity);
            assert_eq!(
                body_velocity(world, 0, entity),
                (Some(Vector2::new(3.0, -4.0)), Some(1.5))
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn a_velocity_set_on_a_built_body_reads_back_directly_and_from_a_worker() {
    let mut world = setup_world();
    let entity = spawn_rigidbody(&mut world);
    build_body(&mut world, entity);
    enter_world(&mut world, |scope| {
        set_velocity(entity, Vector2::UNIT_X, 1.0);
        assert_eq!(velocity(entity), (Vector2::UNIT_X, 1.0));

        enter_deferred();
        begin_script_overlay();
        assert_eq!(velocity(entity), (Vector2::UNIT_X, 1.0));
        set_velocity(entity, Vector2::UNIT_Y, 2.0);
        assert_eq!(velocity(entity), (Vector2::UNIT_Y, 2.0));
        end_script_overlay();
        exit_deferred();

        scope.with_mut(|world| {
            assert_eq!(body_velocity(world, 0, entity), (Some(Vector2::UNIT_X), Some(1.0)));
            assert_eq!(flush_core_commands(world), StatusCode::Ok);
            assert_eq!(body_velocity(world, 0, entity), (Some(Vector2::UNIT_Y), Some(2.0)));
        });
    })
    .expect("no world is bound");
}

#[test]
fn a_velocity_follows_an_unbuilt_body_to_another_physics_world() {
    let mut world = setup_world();
    let direct = spawn_rigidbody(&mut world);
    let deferred = spawn_rigidbody(&mut world);
    enter_world(&mut world, |scope| {
        set_velocity(direct, Vector2::UNIT_X, 1.0);
        move_to_world(direct, 1);
        assert_eq!(velocity(direct), (Vector2::UNIT_X, 1.0));

        enter_deferred();
        begin_script_overlay();
        set_velocity(deferred, Vector2::UNIT_Y, 2.0);
        move_to_world(deferred, 1);
        assert_eq!(velocity(deferred), (Vector2::UNIT_Y, 2.0));
        end_script_overlay();
        exit_deferred();

        scope.with_mut(|world| {
            assert_eq!(flush_core_commands(world), StatusCode::Ok);
            build_body(world, direct);
            build_body(world, deferred);
            assert_eq!(body_velocity(world, 1, direct), (Some(Vector2::UNIT_X), Some(1.0)));
            assert_eq!(body_velocity(world, 1, deferred), (Some(Vector2::UNIT_Y), Some(2.0)));
        });
    })
    .expect("no world is bound");
}

#[test]
fn a_change_of_world_or_body_type_takes_the_body_out_of_its_world() {
    let mut world = setup_world();
    let moved = spawn_rigidbody(&mut world);
    let retyped = spawn_rigidbody(&mut world);
    let kept = spawn_rigidbody(&mut world);
    for entity in [moved, retyped, kept] {
        build_body(&mut world, entity);
    }
    let has_body = |world: &World, entity: FfiEntity| {
        world
            .resource::<PhysicsWorlds2D>()
            .get(WorldId2D(0))
            .is_some_and(|physics| physics.has_body(Entity::from(entity)))
    };
    enter_world(&mut world, |scope| {
        let heavier = FfiRigidbody2D {
            gravity_scale: 3.0,
            ..rigidbody_to_ffi(Rigidbody2D::default())
        };
        assert_eq!(acacia_rigidbody2d_set(kept, Some(&heavier)), StatusCode::Ok);
        move_to_world(moved, 1);

        enter_deferred();
        begin_script_overlay();
        let kinematic = rigidbody_to_ffi(Rigidbody2D::default().with_body_type(acacia_core::BodyType::Kinematic));
        assert_eq!(acacia_rigidbody2d_set(retyped, Some(&kinematic)), StatusCode::Ok);
        end_script_overlay();
        exit_deferred();

        scope.with_mut(|world| {
            assert!(has_body(world, kept));
            assert!(!has_body(world, moved));
            assert!(has_body(world, retyped), "the write is queued");
            assert_eq!(flush_core_commands(world), StatusCode::Ok);
            assert!(!has_body(world, retyped));
        });
    })
    .expect("no world is bound");
}
