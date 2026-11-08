use super::*;

use acacia_physics3d::ffi::conversions::rigidbody_from_ffi;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, clear_commands, end_script_overlay, enter_deferred, exit_deferred,
    flush_core_commands, take_commands,
};

fn reset_dispatch_state() {
    exit_deferred();
    end_script_overlay();
    clear_commands();
}

fn live_rigidbody(gravity_scale: f32) -> FfiRigidbody3D {
    FfiRigidbody3D {
        gravity_scale,
        linear_damping: 0.0,
        angular_damping: 0.0,
        mass_override: 0.0,
        freeze_rotation: FfiBVec3 { x: 0, y: 0, z: 0 },
        freeze_position: FfiBVec3 { x: 0, y: 0, z: 0 },
        body_type: FfiBodyType3D::DYNAMIC,
        ccd_enabled: 0,
        has_mass_override: 0,
    }
}

fn get_rb(entity: FfiEntity) -> FfiRigidbody3D {
    let mut out = live_rigidbody(f32::NAN);
    let status = unsafe { acacia_rigidbody3d_get(entity, &mut out as *mut FfiRigidbody3D) };
    assert_eq!(status, StatusCode::Ok);
    out
}

/// Read-your-writes: in deferred mode, `acacia_rigidbody3d_set` then
/// `acacia_rigidbody3d_get` returns the freshly written value within the same
/// overlay scope, while the live world stays untouched.
#[test]
fn deferred_read_your_writes_gravity_scale() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        scope.with_mut(|world| {
            world.add_component(e, rigidbody_from_ffi(live_rigidbody(1.0)).unwrap())
        });

        enter_deferred();
        begin_script_overlay();

        let status = unsafe {
            acacia_rigidbody3d_set(entity, &live_rigidbody(9.0) as *const FfiRigidbody3D)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(get_rb(entity).gravity_scale, 9.0, "must read its own write");

        // Live component is untouched (write was only deferred + overlaid).
        scope.with_mut(|world| {
            let live = world
                .get_component::<acacia_physics3d::Rigidbody3D>(e)
                .unwrap();
            assert_eq!(live.gravity_scale, 1.0, "live world must not be mutated");
        });

        end_script_overlay();
        exit_deferred();
        clear_commands();
    })
    .expect("no world is bound");
}

/// Field merge: writing the rigidbody with only `gravity_scale` changed (all
/// other fields carried from the live value) reads the new gravity_scale back
/// while the untouched fields still match the live component.
#[test]
fn deferred_rigidbody_write_merges_over_live() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let mut base = live_rigidbody(1.0);
        base.linear_damping = 0.75;
        scope.with_mut(|world| world.add_component(e, rigidbody_from_ffi(base).unwrap()));

        enter_deferred();
        begin_script_overlay();

        // Read live, change only gravity_scale, write back (mirrors a C# wrapper
        // doing `rb.gravityScale = 5.0`).
        let mut next = get_rb(entity);
        next.gravity_scale = 5.0;
        let status = unsafe { acacia_rigidbody3d_set(entity, &next as *const FfiRigidbody3D) };
        assert_eq!(status, StatusCode::Ok);

        let read = get_rb(entity);
        assert_eq!(read.gravity_scale, 5.0, "changed field must read through");
        assert_eq!(
            read.linear_damping, 0.75,
            "untouched field must still match live"
        );

        end_script_overlay();
        exit_deferred();
        clear_commands();
    })
    .expect("no world is bound");
}

/// Cross-script snapshot: script A's pending rigidbody write must NOT leak
/// into script B's overlay scope; B sees the start-of-phase snapshot.
#[test]
fn deferred_cross_script_rigidbody_sees_snapshot() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        scope.with_mut(|world| {
            world.add_component(e, rigidbody_from_ffi(live_rigidbody(1.0)).unwrap())
        });

        enter_deferred();

        begin_script_overlay();
        let status = unsafe {
            acacia_rigidbody3d_set(entity, &live_rigidbody(42.0) as *const FfiRigidbody3D)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(get_rb(entity).gravity_scale, 42.0, "A sees its own write");
        end_script_overlay();

        begin_script_overlay();
        assert_eq!(
            get_rb(entity).gravity_scale,
            1.0,
            "B must see the start-of-phase snapshot, not A's pending write"
        );
        end_script_overlay();

        exit_deferred();
        clear_commands();
    })
    .expect("no world is bound");
}

/// Cross-phase visibility: a deferred rigidbody write is NOT live during the
/// dispatch scope, but after `flush_core_commands` the live component
/// reflects it (the next phase observes the write). The per-script overlay is
/// also cleared once the scope ends, so no pending write survives the flush.
#[test]
fn deferred_rigidbody_write_becomes_live_after_flush() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        scope.with_mut(|world| {
            world.add_component(e, rigidbody_from_ffi(live_rigidbody(1.0)).unwrap())
        });

        enter_deferred();

        // Dispatch scope: write is deferred + overlaid, not applied to the world.
        begin_script_overlay();
        let status = unsafe {
            acacia_rigidbody3d_set(entity, &live_rigidbody(9.0) as *const FfiRigidbody3D)
        };
        assert_eq!(status, StatusCode::Ok);
        end_script_overlay();

        // Overlay cleared at scope end; live component still at the old value.
        assert!(
            acacia_scripting_core::script_commands::overlay_get_rigidbody(e).is_none(),
            "overlay must be cleared after the script scope"
        );
        scope.with_mut(|world| {
            assert_eq!(
                world
                    .get_component::<acacia_physics3d::Rigidbody3D>(e)
                    .unwrap()
                    .gravity_scale,
                1.0,
                "live world must not be mutated before flush"
            );
        });

        exit_deferred();
        scope.with_mut(flush_core_commands);

        scope.with_mut(|world| {
            assert_eq!(
                world
                    .get_component::<acacia_physics3d::Rigidbody3D>(e)
                    .unwrap()
                    .gravity_scale,
                9.0,
                "next phase must observe the flushed rigidbody write"
            );
        });
    })
    .expect("no world is bound");
}

/// Non-deferred (editor) path is unchanged: set writes the live world
/// immediately and get reflects it without any overlay or deferred command.
#[test]
fn non_deferred_rigidbody_writes_are_immediate() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        // Deferred is OFF (editor path).

        let status = unsafe {
            acacia_rigidbody3d_set(entity, &live_rigidbody(6.0) as *const FfiRigidbody3D)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(get_rb(entity).gravity_scale, 6.0);

        scope.with_mut(|world| {
            let live = world
                .get_component::<acacia_physics3d::Rigidbody3D>(acacia_core::Entity::from(entity))
                .unwrap();
            assert_eq!(
                live.gravity_scale, 6.0,
                "live world reflects write immediately"
            );
        });
        assert!(take_commands().is_empty(), "immediate path must not defer");
    })
    .expect("no world is bound");
}
