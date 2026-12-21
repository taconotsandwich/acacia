use super::*;
use acacia_animation3d::{ParameterLayout, engine};
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_scripting_core::error_buffer::peek_last_error;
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

fn animator_world() -> (World, Entity) {
    let mut world = World::new();
    let entity = world.spawn();
    world.insert(
        entity,
        engine::animator_new(AssetId::NIL, 0, &ParameterLayout::default()),
    );
    (world, entity)
}

fn lod(world: &World, entity: Entity) -> (AnimationLodMode, u8) {
    let animator = world.get::<Animator3D>(entity).unwrap();
    (animator.lod_mode(), animator.lod_level())
}

/// The mode and level as a script reads them.
unsafe fn read(entity: FfiEntity) -> (u8, u8) {
    let (mut mode, mut level) = (255, 255);
    // SAFETY: both outputs are live locals.
    unsafe {
        assert_eq!(acacia_animator3d_get_lod_mode(entity, &mut mode), StatusCode::Ok);
        assert_eq!(acacia_animator3d_get_lod_level(entity, &mut level), StatusCode::Ok);
    }
    (mode, level)
}

#[test]
fn lod_level_write_takes_the_level_from_the_view() {
    crate::register();
    let _guard = DispatchGuard;
    let (mut world, entity) = animator_world();
    let ffi_entity = FfiEntity::from(entity);
    // SAFETY: `read` passes only its own live locals.
    enter_world(&mut world, |_| unsafe {
        assert_eq!(read(ffi_entity), (0, 0));
        assert_eq!(acacia_animator3d_set_lod_level(ffi_entity, 2), StatusCode::Ok);
        assert_eq!(read(ffi_entity), (1, 2));
        // The view takes over from the level it was handed.
        assert_eq!(acacia_animator3d_set_lod_mode(ffi_entity, 0), StatusCode::Ok);
        assert_eq!(read(ffi_entity), (0, 2));
        assert_eq!(acacia_animator3d_set_lod_mode(ffi_entity, 1), StatusCode::Ok);
        assert_eq!(read(ffi_entity), (1, 2));
        assert_eq!(
            acacia_animator3d_get_lod_mode(ffi_entity, std::ptr::null_mut()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_animator3d_get_lod_level(ffi_entity, std::ptr::null_mut()),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
    assert_eq!(lod(&world, entity), (AnimationLodMode::Manual, 2));
}

#[test]
fn lod_mode_rejects_unknown_values_without_writing() {
    crate::register();
    let _guard = DispatchGuard;
    let (mut world, entity) = animator_world();
    enter_world(&mut world, |_| {
        for deferred in [false, true] {
            if deferred {
                begin_script_overlay();
                enter_deferred();
            }
            assert_eq!(
                // SAFETY: the export takes no pointers.
                unsafe { acacia_animator3d_set_lod_mode(entity.into(), 2) },
                StatusCode::InvalidArgument
            );
            assert_eq!(peek_last_error(), "animation LOD mode must be view (0) or manual (1)");
        }
    })
    .expect("no world is bound");
    assert!(take_commands().is_empty());
    assert_eq!(lod(&world, entity), (AnimationLodMode::View, 0));
}

/// Runs `script` in deferred mode with `world` bound, leaving queued commands pending.
fn deferred(world: &mut World, entity: Entity, script: impl FnOnce(FfiEntity)) {
    enter_world(world, |_| {
        begin_script_overlay();
        enter_deferred();
        script(entity.into());
        exit_deferred();
        end_script_overlay();
    })
    .expect("no world is bound");
}

#[test]
fn deferred_lod_writes_apply_in_order() {
    crate::register();
    let _guard = DispatchGuard;
    let (mut world, entity) = animator_world();
    // SAFETY: the export takes no pointers.
    deferred(&mut world, entity, |entity| unsafe {
        assert_eq!(acacia_animator3d_set_lod_level(entity, 2), StatusCode::Ok);
        assert_eq!(read(entity), (1, 2));
    });
    assert_eq!(lod(&world, entity), (AnimationLodMode::View, 0));
    flush_core_commands(&mut world);
    assert_eq!(lod(&world, entity), (AnimationLodMode::Manual, 2));

    // SAFETY: the export takes no pointers.
    deferred(&mut world, entity, |entity| unsafe {
        assert_eq!(acacia_animator3d_set_lod_level(entity, 3), StatusCode::Ok);
        assert_eq!(acacia_animator3d_set_lod_mode(entity, 0), StatusCode::Ok);
        assert_eq!(read(entity), (0, 3));
    });
    assert_eq!(lod(&world, entity), (AnimationLodMode::Manual, 2));
    flush_core_commands(&mut world);
    // Applied the other way round, the level write would leave Manual.
    assert_eq!(lod(&world, entity), (AnimationLodMode::View, 3));
}

#[test]
fn deferred_lod_writes_reject_dead_or_missing_animators() {
    crate::register();
    let _guard = DispatchGuard;
    let mut world = World::new();
    let entity = world.spawn();
    world.register_component::<Animator3D>("Animator3D");
    begin_script_overlay();
    enter_deferred();
    let write = |world: &mut World, expected: StatusCode| {
        // SAFETY: the export takes no pointers.
        enter_world(world, |_| unsafe {
            assert_eq!(acacia_animator3d_set_lod_mode(entity.into(), 1), expected);
            assert_eq!(acacia_animator3d_set_lod_level(entity.into(), 1), expected);
        })
        .expect("no world is bound");
    };
    write(&mut world, StatusCode::ComponentNotFound);
    assert!(world.despawn(entity));
    write(&mut world, StatusCode::EntityDead);
    assert!(take_commands().is_empty());
}
