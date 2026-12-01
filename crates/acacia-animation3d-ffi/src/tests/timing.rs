use super::*;
use acacia_animation3d::{AnimationUpdateMode, Animator3D, ParameterLayout};
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{enter_deferred, exit_deferred};

struct DispatchGuard;

impl Drop for DispatchGuard {
    fn drop(&mut self) {
        exit_deferred();
        acacia_scripting_ffi::domain_commands::clear_domain_commands();
    }
}

#[test]
fn update_mode_validates_and_applies_direct_and_deferred_writes() {
    crate::register();
    let _guard = DispatchGuard;
    let mut world = World::new();
    let entity = world.spawn();
    world.insert(entity, Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default()));
    let ffi_entity = FfiEntity::from(entity);
    let mut mode = 255;
    // SAFETY: `mode` is a live local the export writes once.
    enter_world(&mut world, |_| unsafe {
        assert_eq!(acacia_animator3d_get_update_mode(ffi_entity, &mut mode), StatusCode::Ok);
        assert_eq!(mode, 0);
        assert_eq!(acacia_animator3d_set_update_mode(ffi_entity, 1), StatusCode::Ok);
        assert_eq!(acacia_animator3d_get_update_mode(ffi_entity, &mut mode), StatusCode::Ok);
        assert_eq!(mode, 1);
        assert_eq!(
            acacia_animator3d_set_update_mode(ffi_entity, 2),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_animator3d_get_update_mode(ffi_entity, std::ptr::null_mut()),
            StatusCode::InvalidArgument
        );
        enter_deferred();
        assert_eq!(acacia_animator3d_set_update_mode(ffi_entity, 0), StatusCode::Ok);
    })
    .expect("no world is bound");
    assert_eq!(
        world.get::<Animator3D>(entity).unwrap().update_mode,
        AnimationUpdateMode::Fixed
    );
    let commands = acacia_scripting_ffi::domain_commands::take_domain_commands();
    assert_eq!(commands.len(), 1);
    exit_deferred();
    acacia_scripting_ffi::domain_commands::apply_domain_commands(&mut world, commands);
    assert_eq!(
        world.get::<Animator3D>(entity).unwrap().update_mode,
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
    enter_deferred();
    assert_eq!(set_update_mode(&mut world), StatusCode::ComponentNotFound);
    assert!(world.despawn(entity));
    assert_eq!(set_update_mode(&mut world), StatusCode::EntityDead);
    assert!(acacia_scripting_ffi::domain_commands::take_domain_commands().is_empty());
}

#[test]
fn clock_validates_and_applies_direct_and_deferred_writes() {
    crate::register();
    let _guard = DispatchGuard;
    let mut world = World::new();
    let entity = world.spawn();
    world.insert(entity, Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default()));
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

            enter_deferred();
            assert_eq!(
                acacia_animator3d_set_clock(ffi_entity, b"real".as_ptr(), 4),
                StatusCode::Ok
            );
        }
    })
    .expect("no world is bound");
    assert_eq!(
        world.get::<Animator3D>(entity).unwrap().clock,
        acacia_core::ClockId::new("cutscene").unwrap()
    );
    let commands = acacia_scripting_ffi::domain_commands::take_domain_commands();
    assert_eq!(commands.len(), 1);
    exit_deferred();
    acacia_scripting_ffi::domain_commands::apply_domain_commands(&mut world, commands);
    assert_eq!(
        world.get::<Animator3D>(entity).unwrap().clock,
        acacia_core::ClockId::REAL
    );
}
