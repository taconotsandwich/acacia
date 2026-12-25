use super::*;
use acacia_animation_core::{AnimationUpdateMode, ParameterLayout};
use acacia_animation3d::{Animator3D, engine};
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, clear_commands, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
    take_commands,
};

struct DispatchGuard;

impl Drop for DispatchGuard {
    fn drop(&mut self) {
        exit_deferred();
        end_script_overlay();
        clear_commands();
        acacia_scripting_ffi::domain_commands::clear_domain_commands();
    }
}

#[test]
fn update_mode_validates_and_applies_direct_and_deferred_writes() {
    crate::register();
    let _guard = DispatchGuard;
    let mut world = World::new();
    let entity = world.spawn();
    world.insert(
        entity,
        engine::animator_new(AssetId::NIL, 0, &ParameterLayout::default()),
    );
    let ffi_entity = FfiEntity::from(entity);
    let mut mode = 255;
    // SAFETY: `mode` is a live local the export writes once.
    enter_world(&mut world, |_| unsafe {
        assert_eq!(
            acacia_animator3d_get_update_mode(ffi_entity, Out::from(&mut mode)),
            StatusCode::Ok
        );
        assert_eq!(mode, 0);
        assert_eq!(acacia_animator3d_set_update_mode(ffi_entity, 1), StatusCode::Ok);
        assert_eq!(
            acacia_animator3d_get_update_mode(ffi_entity, Out::from(&mut mode)),
            StatusCode::Ok
        );
        assert_eq!(mode, 1);
        assert_eq!(
            acacia_animator3d_set_update_mode(ffi_entity, 2),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_animator3d_get_update_mode(ffi_entity, Out::null()),
            StatusCode::InvalidArgument
        );
        begin_script_overlay();
        enter_deferred();
        assert_eq!(acacia_animator3d_set_update_mode(ffi_entity, 0), StatusCode::Ok);
        assert_eq!(
            acacia_animator3d_get_update_mode(ffi_entity, Out::from(&mut mode)),
            StatusCode::Ok
        );
        assert_eq!(mode, 0, "deferred read sees pending overlay value");
    })
    .expect("no world is bound");
    assert_eq!(
        world.get::<Animator3D>(entity).unwrap().update_mode(),
        AnimationUpdateMode::Fixed
    );
    exit_deferred();
    end_script_overlay();
    flush_core_commands(&mut world);
    assert_eq!(
        world.get::<Animator3D>(entity).unwrap().update_mode(),
        AnimationUpdateMode::Frame
    );
}

#[test]
fn deferred_update_mode_rejects_dead_or_missing_animators() {
    crate::register();
    let _guard = DispatchGuard;
    let mut world = World::new();
    let entity = world.spawn();
    world.register_component::<Animator3D>("Animator3D");
    let set_update_mode = |world: &mut World| {
        // SAFETY: the export takes no pointers.
        enter_world(world, |_| unsafe {
            acacia_animator3d_set_update_mode(entity.into(), 1)
        })
        .expect("no world is bound")
    };
    begin_script_overlay();
    enter_deferred();
    assert_eq!(set_update_mode(&mut world), StatusCode::ComponentNotFound);
    assert!(world.despawn(entity));
    assert_eq!(set_update_mode(&mut world), StatusCode::EntityDead);
    assert!(take_commands().is_empty());
}

#[test]
fn clock_validates_and_applies_direct_and_deferred_writes() {
    crate::register();
    let _guard = DispatchGuard;
    let mut world = World::new();
    let entity = world.spawn();
    world.insert(
        entity,
        engine::animator_new(AssetId::NIL, 0, &ParameterLayout::default()),
    );
    let ffi_entity = FfiEntity::from(entity);
    let mut buf = [0_u8; 64];
    let mut len = 0_u32;
    enter_world(&mut world, |_| {
        // SAFETY: Buffers `buf` (64 bytes), `len`, and static name slices match their declared lengths.
        unsafe {
            assert_eq!(
                acacia_animator3d_get_clock(ffi_entity, buf.as_mut_ptr(), 64, Out::from(&mut len)),
                StatusCode::Ok
            );
            assert_eq!(&buf[..len as usize], b"game");

            assert_eq!(
                acacia_animator3d_set_clock(ffi_entity, b"cutscene".as_ptr(), 8),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_animator3d_get_clock(ffi_entity, buf.as_mut_ptr(), 64, Out::from(&mut len)),
                StatusCode::Ok
            );
            assert_eq!(&buf[..len as usize], b"cutscene");

            assert_eq!(
                acacia_animator3d_set_clock(ffi_entity, b"".as_ptr(), 0),
                StatusCode::InvalidArgument
            );

            begin_script_overlay();
            enter_deferred();
            assert_eq!(
                acacia_animator3d_set_clock(ffi_entity, b"real".as_ptr(), 4),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_animator3d_get_clock(ffi_entity, buf.as_mut_ptr(), 64, Out::from(&mut len)),
                StatusCode::Ok
            );
            assert_eq!(&buf[..len as usize], b"real");
        }
    })
    .expect("no world is bound");
    assert_eq!(
        engine::animator_clock_id(&world.get::<Animator3D>(entity).unwrap()),
        acacia_core::ClockId::new("cutscene").unwrap()
    );
    exit_deferred();
    end_script_overlay();
    flush_core_commands(&mut world);
    assert_eq!(
        engine::animator_clock_id(&world.get::<Animator3D>(entity).unwrap()),
        acacia_core::ClockId::REAL
    );
}

#[test]
fn deferred_speed_rejects_non_finite_without_queueing() {
    crate::register();
    let _guard = DispatchGuard;
    let mut world = World::new();
    let entity = world.spawn();
    world.insert(
        entity,
        engine::animator_new(AssetId::NIL, 0, &ParameterLayout::default()),
    );
    let ffi_entity = FfiEntity::from(entity);
    enter_world(&mut world, |_| {
        begin_script_overlay();
        enter_deferred();
        assert_eq!(
            acacia_animator3d_set_speed(ffi_entity, f32::NAN),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_animator3d_set_speed(ffi_entity, f32::INFINITY),
            StatusCode::InvalidArgument
        );
        let mut speed = 0.0_f32;
        assert_eq!(
            acacia_animator3d_get_speed(ffi_entity, Out::from(&mut speed)),
            StatusCode::Ok
        );
        assert_eq!(speed, 1.0);
        assert!(take_commands().is_empty());

        assert_eq!(acacia_animator3d_set_speed(ffi_entity, 2.5), StatusCode::Ok);
        assert_eq!(
            acacia_animator3d_get_speed(ffi_entity, Out::from(&mut speed)),
            StatusCode::Ok
        );
        assert_eq!(speed, 2.5);
    })
    .expect("no world is bound");
    assert_eq!(world.get::<Animator3D>(entity).unwrap().speed(), 1.0);
    exit_deferred();
    end_script_overlay();
    flush_core_commands(&mut world);
    assert_eq!(world.get::<Animator3D>(entity).unwrap().speed(), 2.5);
}
