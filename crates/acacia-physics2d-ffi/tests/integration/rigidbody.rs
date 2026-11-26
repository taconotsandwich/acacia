//! The `Rigidbody2D` entry points: whole-component get/set, velocity, force,
//! torque and wake-up, in both the immediate and the deferred path.
//!
//! No case here needs a live physics body -- the velocity and wake-up setters
//! are only asserted to route through the deferred queue without touching the
//! live world, which is exactly what a world with no bodies observes. The one
//! case that needs a live world, the gravity setter, is in `gravity.rs`.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_physics2d::resources::{ForceBuffer2D, PhysicsWorlds2D};
use acacia_physics2d::{Collider2D, PhysicsBackend2D, PhysicsConfig2D, Rigidbody2D};
use acacia_physics2d_ffi::rigidbody::{
    acacia_rigidbody2d_apply_force, acacia_rigidbody2d_apply_force_at_point,
    acacia_rigidbody2d_apply_impulse, acacia_rigidbody2d_apply_impulse_at_point,
    acacia_rigidbody2d_apply_torque, acacia_rigidbody2d_apply_torque_impulse,
    acacia_rigidbody2d_get, acacia_rigidbody2d_set, acacia_rigidbody2d_set_angular_velocity,
    acacia_rigidbody2d_set_linear_velocity, acacia_rigidbody2d_wake_up,
};
use acacia_physics2d_ffi::types::{
    FORCE_MODE_2D_FORCE, FORCE_MODE_2D_IMPULSE, FfiBVec2, FfiRigidbody2D, rigidbody_from_ffi,
};
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{clear_commands, flush_core_commands, take_commands};
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode};

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<Rigidbody2D>("Rigidbody2D");
    world.register_component::<Collider2D>("Collider2D");
    world.insert_resource(ForceBuffer2D::default());
    world.insert_resource(PhysicsWorlds2D::from_backend_factory(
        // No case here creates a physics world, so the factory is never called.
        std::sync::Arc::new(|_gravity: glam::Vec2| -> Box<dyn PhysicsBackend2D> { unreachable!() }),
        glam::Vec2::new(0.0, -9.81),
    ));
    world.insert_resource(PhysicsConfig2D::default());
    world
}

#[test]
fn rigidbody_2d_set_and_get_round_trip() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let e = acacia_scripting_core::ffi::entity::acacia_entity_create();

        let rb = FfiRigidbody2D {
            gravity_scale: 0.5,
            linear_damping: 0.1,
            angular_damping: 0.2,
            mass_override: 7.5,
            world_id: 0,
            freeze_position: FfiBVec2 { x: 1, y: 0 },
            body_type: 1,
            freeze_rotation: 1,
            ccd_enabled: 1,
            has_mass_override: 1,
            interpolation: 1,
        };
        assert_eq!(acacia_rigidbody2d_set(e, Some(&rb)), StatusCode::Ok);
        let out = get_rb_2d(e);
        assert_eq!(out.gravity_scale, 0.5);
        assert_eq!(out.linear_damping, 0.1);
        assert_eq!(out.angular_damping, 0.2);
        assert_eq!(out.mass_override, 7.5);
        assert_eq!(out.body_type, 1);
        assert_eq!(out.freeze_rotation, 1);
        assert_eq!(out.freeze_position.x, 1);
        assert_eq!(out.freeze_position.y, 0);
        assert_eq!(out.ccd_enabled, 1);
        assert_eq!(out.has_mass_override, 1);
        assert_eq!(out.interpolation, 1);
    })
    .expect("no world is bound");
}

#[test]
fn rigidbody_2d_set_rejects_invalid_ffi_values() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let e = acacia_scripting_core::ffi::entity::acacia_entity_create();

        let mut rb = rb_2d(1.0);
        rb.body_type = 255;
        assert_eq!(
            acacia_rigidbody2d_set(e, Some(&rb)),
            StatusCode::InvalidArgument
        );

        rb = rb_2d(1.0);
        rb.interpolation = 255;
        assert_eq!(
            acacia_rigidbody2d_set(e, Some(&rb)),
            StatusCode::InvalidArgument
        );

        rb = rb_2d(f32::NAN);
        assert_eq!(
            acacia_rigidbody2d_set(e, Some(&rb)),
            StatusCode::InvalidArgument
        );

        rb = rb_2d(1.0);
        rb.has_mass_override = 1;
        rb.mass_override = 0.0;
        assert_eq!(
            acacia_rigidbody2d_set(e, Some(&rb)),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

#[test]
fn apply_force_buffer_round_trip() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let e = acacia_scripting_core::ffi::entity::acacia_entity_create();

        let f = FfiVec2 { x: 1.0, y: 2.0 };
        assert_eq!(
            acacia_rigidbody2d_apply_force(e, Some(&f), FORCE_MODE_2D_IMPULSE),
            StatusCode::Ok
        );
        scope.with_mut(|world| {
            let buf = world.get_resource::<ForceBuffer2D>().unwrap();
            assert_eq!(buf.len(), 1);
        });
    })
    .expect("no world is bound");
}

#[test]
fn rigidbody_2d_operations_reject_invalid_values_before_world_lookup() {
    let entity = FfiEntity(1);
    let invalid_vec = FfiVec2 {
        x: f32::NAN,
        y: 0.0,
    };
    let valid_vec = FfiVec2 { x: 1.0, y: 0.0 };

    assert_eq!(
        acacia_rigidbody2d_apply_force(entity, Some(&invalid_vec), FORCE_MODE_2D_FORCE),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_rigidbody2d_apply_force(entity, Some(&valid_vec), 255),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_rigidbody2d_set_linear_velocity(entity, Some(&invalid_vec)),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_rigidbody2d_apply_torque(entity, f32::NAN),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_rigidbody2d_set_angular_velocity(entity, f32::INFINITY),
        StatusCode::InvalidArgument
    );
}

// -------------------------------------------------------------------
// Deferred dispatch: read-through overlay + world-command flush.
// Mirrors the 3D `acacia_rigidbody3d_*` deferred tests.
// -------------------------------------------------------------------

use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred,
};

/// Reset all thread-local dispatch state so deferred tests are independent
/// of one another and of any non-deferred test that ran first on this
/// thread.
fn reset_dispatch_state() {
    exit_deferred();
    end_script_overlay();
    clear_commands();
}

fn rb_2d(gravity_scale: f32) -> FfiRigidbody2D {
    FfiRigidbody2D {
        gravity_scale,
        linear_damping: 0.0,
        angular_damping: 0.0,
        mass_override: 0.0,
        world_id: 0,
        freeze_position: FfiBVec2 { x: 0, y: 0 },
        body_type: 0,
        freeze_rotation: 0,
        ccd_enabled: 0,
        has_mass_override: 0,
        interpolation: 0,
    }
}

fn get_rb_2d(entity: FfiEntity) -> FfiRigidbody2D {
    let mut out = rb_2d(0.0);
    assert_eq!(
        acacia_rigidbody2d_get(entity, Out::from(&mut out)),
        StatusCode::Ok
    );
    out
}

/// Read-your-writes: in deferred mode, `acacia_rigidbody2d_set` then
/// `acacia_rigidbody2d_get` returns the freshly written value within the
/// same overlay scope, while the live component stays untouched.
#[test]
fn deferred_read_your_writes_gravity_scale_2d() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = Entity::from(entity);
        scope.with_mut(|world| world.add_component(e, rigidbody_from_ffi(rb_2d(1.0)).unwrap()));

        enter_deferred();
        begin_script_overlay();

        assert_eq!(
            acacia_rigidbody2d_set(entity, Some(&rb_2d(9.0))),
            StatusCode::Ok
        );
        assert_eq!(
            get_rb_2d(entity).gravity_scale,
            9.0,
            "must read its own pending write"
        );

        // Live component is untouched (write was only deferred + overlaid).
        scope.with_mut(|world| {
            assert_eq!(
                world.get_component::<Rigidbody2D>(e).unwrap().gravity_scale,
                1.0,
                "live world must not be mutated mid-dispatch"
            );
        });

        reset_dispatch_state();
    })
    .expect("no world is bound");
}

/// Cross-script snapshot: script A's pending rigidbody write must NOT leak
/// into script B's overlay scope; B sees the start-of-phase snapshot.
#[test]
fn deferred_cross_script_rigidbody_sees_snapshot_2d() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = Entity::from(entity);
        scope.with_mut(|world| world.add_component(e, rigidbody_from_ffi(rb_2d(1.0)).unwrap()));

        enter_deferred();

        begin_script_overlay();
        assert_eq!(
            acacia_rigidbody2d_set(entity, Some(&rb_2d(42.0))),
            StatusCode::Ok
        );
        assert_eq!(
            get_rb_2d(entity).gravity_scale,
            42.0,
            "A sees its own write"
        );
        end_script_overlay();

        begin_script_overlay();
        assert_eq!(
            get_rb_2d(entity).gravity_scale,
            1.0,
            "B must see the start-of-phase snapshot, not A's pending write"
        );
        end_script_overlay();

        reset_dispatch_state();
    })
    .expect("no world is bound");
}

/// Cross-phase visibility: a deferred rigidbody write is NOT live during the
/// dispatch scope, but after `flush_core_commands` the live component
/// reflects it (the next phase observes the write). The per-script overlay
/// is also cleared once the scope ends, so no pending write survives the
/// flush.
#[test]
fn deferred_rigidbody_write_becomes_live_after_flush_2d() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = Entity::from(entity);
        scope.with_mut(|world| world.add_component(e, rigidbody_from_ffi(rb_2d(1.0)).unwrap()));

        enter_deferred();

        begin_script_overlay();
        assert_eq!(
            acacia_rigidbody2d_set(entity, Some(&rb_2d(9.0))),
            StatusCode::Ok
        );
        end_script_overlay();

        // Overlay cleared at scope end; live component still at the old value.
        assert!(
            acacia_scripting_core::script_commands::overlay_get_rigidbody_2d(e).is_none(),
            "overlay must be cleared after the script scope"
        );
        scope.with_mut(|world| {
            assert_eq!(
                world.get_component::<Rigidbody2D>(e).unwrap().gravity_scale,
                1.0,
                "live world must not be mutated before flush"
            );
        });

        exit_deferred();
        scope.with_mut(flush_core_commands);

        scope.with_mut(|world| {
            assert_eq!(
                world.get_component::<Rigidbody2D>(e).unwrap().gravity_scale,
                9.0,
                "next phase must observe the flushed rigidbody write"
            );
        });

        reset_dispatch_state();
    })
    .expect("no world is bound");
}

/// Non-deferred (editor) path is unchanged: set writes the live world
/// immediately, get reflects it, and nothing is enqueued.
#[test]
fn non_deferred_rigidbody_2d_writes_are_immediate() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = Entity::from(entity);
        // Deferred is OFF (editor path).

        assert_eq!(
            acacia_rigidbody2d_set(entity, Some(&rb_2d(6.0))),
            StatusCode::Ok
        );
        assert_eq!(get_rb_2d(entity).gravity_scale, 6.0);
        scope.with_mut(|world| {
            assert_eq!(
                world.get_component::<Rigidbody2D>(e).unwrap().gravity_scale,
                6.0,
                "live world reflects write immediately"
            );
        });
        assert!(take_commands().is_empty(), "immediate path must not defer");

        reset_dispatch_state();
    })
    .expect("no world is bound");
}

/// Velocity / force / torque setters enqueue (instead of mutating) in
/// deferred mode and do not touch the force buffer until flush.
#[test]
fn deferred_force_and_velocity_setters_enqueue_2d() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();

        enter_deferred();
        begin_script_overlay();

        let f = FfiVec2 { x: 1.0, y: 2.0 };
        assert_eq!(
            acacia_rigidbody2d_apply_force(entity, Some(&f), FORCE_MODE_2D_IMPULSE),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_rigidbody2d_apply_impulse(entity, Some(&f)),
            StatusCode::Ok
        );
        assert_eq!(acacia_rigidbody2d_apply_torque(entity, 3.0), StatusCode::Ok);
        assert_eq!(
            acacia_rigidbody2d_apply_torque_impulse(entity, 4.0),
            StatusCode::Ok
        );
        let v = FfiVec2 { x: 5.0, y: 6.0 };
        assert_eq!(
            acacia_rigidbody2d_set_linear_velocity(entity, Some(&v)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_rigidbody2d_set_angular_velocity(entity, 7.0),
            StatusCode::Ok
        );
        assert_eq!(acacia_rigidbody2d_wake_up(entity), StatusCode::Ok);

        end_script_overlay();

        // Nothing applied to the live force buffer yet.
        scope.with_mut(|world| {
            assert_eq!(
                world.get_resource::<ForceBuffer2D>().unwrap().len(),
                0,
                "deferred force/velocity writes must not touch the live world mid-dispatch"
            );
        });

        exit_deferred();
        scope.with_mut(flush_core_commands);

        // After flush, the two force/impulse entries plus the two torque
        // entries are in the buffer (4 total). Velocity / wake-up resolve a
        // world that was never created, so they are safely skipped.
        scope.with_mut(|world| {
            assert_eq!(
                world.get_resource::<ForceBuffer2D>().unwrap().len(),
                4,
                "flush must replay the queued force/impulse/torque commands"
            );
        });

        reset_dispatch_state();
    })
    .expect("no world is bound");
}

#[test]
fn apply_force_at_point_null_force_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let point = FfiVec2 { x: 0.0, y: 0.0 };
        assert_eq!(
            acacia_rigidbody2d_apply_force_at_point(entity, None, Some(&point)),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "force: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn apply_force_at_point_null_point_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let force = FfiVec2 { x: 1.0, y: 0.0 };
        assert_eq!(
            acacia_rigidbody2d_apply_force_at_point(entity, Some(&force), None),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "point: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn apply_impulse_at_point_null_impulse_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let point = FfiVec2 { x: 0.0, y: 0.0 };
        assert_eq!(
            acacia_rigidbody2d_apply_impulse_at_point(entity, None, Some(&point)),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "impulse: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn apply_impulse_at_point_null_point_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let impulse = FfiVec2 { x: 1.0, y: 0.0 };
        assert_eq!(
            acacia_rigidbody2d_apply_impulse_at_point(entity, Some(&impulse), None),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "point: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn apply_force_at_point_non_finite_force_returns_invalid_argument() {
    let entity = FfiEntity(1);
    let nan_force = FfiVec2 {
        x: f32::NAN,
        y: 0.0,
    };
    let point = FfiVec2 { x: 0.0, y: 0.0 };
    assert_eq!(
        acacia_rigidbody2d_apply_force_at_point(entity, Some(&nan_force), Some(&point)),
        StatusCode::InvalidArgument
    );
}

#[test]
fn apply_force_at_point_non_finite_point_returns_invalid_argument() {
    let entity = FfiEntity(1);
    let force = FfiVec2 { x: 1.0, y: 0.0 };
    let inf_point = FfiVec2 {
        x: f32::INFINITY,
        y: 0.0,
    };
    assert_eq!(
        acacia_rigidbody2d_apply_force_at_point(entity, Some(&force), Some(&inf_point)),
        StatusCode::InvalidArgument
    );
}

#[test]
fn apply_impulse_at_point_non_finite_impulse_returns_invalid_argument() {
    let entity = FfiEntity(1);
    let nan_impulse = FfiVec2 {
        x: 0.0,
        y: f32::NAN,
    };
    let point = FfiVec2 { x: 0.0, y: 0.0 };
    assert_eq!(
        acacia_rigidbody2d_apply_impulse_at_point(entity, Some(&nan_impulse), Some(&point)),
        StatusCode::InvalidArgument
    );
}

#[test]
fn apply_impulse_at_point_non_finite_point_returns_invalid_argument() {
    let entity = FfiEntity(1);
    let impulse = FfiVec2 { x: 1.0, y: 0.0 };
    let nan_point = FfiVec2 {
        x: 0.0,
        y: f32::NAN,
    };
    assert_eq!(
        acacia_rigidbody2d_apply_impulse_at_point(entity, Some(&impulse), Some(&nan_point)),
        StatusCode::InvalidArgument
    );
}

#[test]
fn apply_force_at_point_immediate_writes_to_buffer() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();

        let force = FfiVec2 { x: 1.0, y: 2.0 };
        let point = FfiVec2 { x: 3.0, y: 4.0 };
        assert_eq!(
            acacia_rigidbody2d_apply_force_at_point(entity, Some(&force), Some(&point)),
            StatusCode::Ok
        );
        scope.with_mut(|world| assert_eq!(world.get_resource::<ForceBuffer2D>().unwrap().len(), 1));
    })
    .expect("no world is bound");
}

#[test]
fn apply_impulse_at_point_immediate_writes_to_buffer() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();

        let impulse = FfiVec2 { x: 1.0, y: 2.0 };
        let point = FfiVec2 { x: 3.0, y: 4.0 };
        assert_eq!(
            acacia_rigidbody2d_apply_impulse_at_point(entity, Some(&impulse), Some(&point)),
            StatusCode::Ok
        );
        scope.with_mut(|world| assert_eq!(world.get_resource::<ForceBuffer2D>().unwrap().len(), 1));
    })
    .expect("no world is bound");
}

#[test]
fn deferred_at_point_commands_enqueue_and_flush_2d() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();

        enter_deferred();
        begin_script_overlay();

        let force = FfiVec2 { x: 1.0, y: 0.0 };
        let impulse = FfiVec2 { x: 0.0, y: 1.0 };
        let point = FfiVec2 { x: 5.0, y: 5.0 };
        assert_eq!(
            acacia_rigidbody2d_apply_force_at_point(entity, Some(&force), Some(&point)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_rigidbody2d_apply_impulse_at_point(entity, Some(&impulse), Some(&point)),
            StatusCode::Ok
        );

        end_script_overlay();

        // Nothing in the buffer yet.
        scope.with_mut(|world| {
            assert_eq!(
                world.get_resource::<ForceBuffer2D>().unwrap().len(),
                0,
                "deferred at-point writes must not touch the live world mid-dispatch"
            );
        });

        exit_deferred();
        scope.with_mut(flush_core_commands);

        scope.with_mut(|world| {
            assert_eq!(
                world.get_resource::<ForceBuffer2D>().unwrap().len(),
                2,
                "flush must replay the queued at-point force/impulse commands"
            );
        });

        reset_dispatch_state();
    })
    .expect("no world is bound");
}
