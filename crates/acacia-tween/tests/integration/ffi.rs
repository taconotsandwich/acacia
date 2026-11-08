//! FFI-surface tests for the tween system (see spec 7f §5).
//!
//! Each test sets the thread-local World pointer, exercises the `extern "C"`
//! entry points exposed by `acacia_tween::ffi`, and clears the pointer on the
//! way out so other tests start clean. Two further tests hold the domain FFI
//! contract: the export table names every `#[unsafe(no_mangle)]` item this crate
//! declares, and every name in it is carried by the runtime's generated
//! retention list.

use std::path::Path;

use acacia_core::Entity;
use acacia_ecs::transform3d::LocalTransform3D;
use acacia_ecs::world::World;
use acacia_scripting_core::domain_ffi::unregistered_domain_ffi_exports;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiEntity, StatusCode};
use acacia_tween::completion::{CompletionQueueFfi, CompletionTable, TweenCompleted};
use acacia_tween::ease::EaseKind;
use acacia_tween::ffi::{
    DOMAIN_FFI_EXPORTS, TweenCompletedFfi, TweenDebugInfoFfi, acacia_tween_active_count,
    acacia_tween_complete, acacia_tween_create_position, acacia_tween_debug_list,
    acacia_tween_drain_completions, acacia_tween_init, acacia_tween_is_active, acacia_tween_kill,
    acacia_tween_kill_all_for_entity, acacia_tween_pause, acacia_tween_resume,
    acacia_tween_set_ease, acacia_tween_set_on_complete,
};
use acacia_tween::pool::TweenPool;
use acacia_tween::registry::TweenRegistry;
use acacia_tween::system::tween_system_tick;
use glam::Vec3;

mod create;

const EPS: f32 = 1e-4;

fn ffi_entity(entity: Entity) -> FfiEntity {
    let bits = (entity.generation() as u64) << 32 | entity.index() as u64;
    FfiEntity(bits)
}

fn make_world(capacity: u32) -> World {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.register_event::<TweenCompleted>();
    world.insert_resource(TweenPool::new(capacity));
    world.insert_resource(TweenRegistry::default());
    world.insert_resource(CompletionTable::new(capacity.max(1)));
    world.insert_resource(CompletionQueueFfi::default());
    world
}

fn spawn_with_transform(world: &mut World) -> Entity {
    let e = world.spawn();
    world.add_component(e, LocalTransform3D::identity());
    e
}

#[test]
fn init_inserts_resources() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_tween_init(64), StatusCode::Ok);

        scope.with_mut(|world| assert!(world.get_resource::<TweenPool>().is_some()));
        scope.with_mut(|world| assert_eq!(world.resource::<TweenPool>().capacity(), 64));
        scope.with_mut(|world| assert!(world.get_resource::<TweenRegistry>().is_some()));
        scope.with_mut(|world| assert!(world.get_resource::<CompletionTable>().is_some()));
        scope.with_mut(|world| assert!(world.get_resource::<CompletionQueueFfi>().is_some()));
    })
    .expect("no world is bound");
}

#[test]
fn create_position_returns_handle() {
    let mut world = make_world(8);
    let entity = spawn_with_transform(&mut world);
    enter_world(&mut world, |_| {
        let mut index = u32::MAX;
        let mut generation = u32::MAX;
        let status = acacia_tween_create_position(
            ffi_entity(entity),
            5.0,
            0.0,
            0.0,
            1.0,
            &mut index,
            &mut generation,
        );

        assert_eq!(status, StatusCode::Ok);
        assert!(index < 8, "index {index} must be < capacity");
        // First allocation gets generation 0 in the fresh pool.
        assert_eq!(generation, 0);
    })
    .expect("no world is bound");
}

#[test]
fn create_position_dead_entity_returns_entity_dead() {
    let mut world = make_world(8);
    let entity = spawn_with_transform(&mut world);
    assert!(world.despawn(entity));
    enter_world(&mut world, |_| {
        let mut index = 0u32;
        let mut generation = 0u32;
        let status = acacia_tween_create_position(
            ffi_entity(entity),
            1.0,
            0.0,
            0.0,
            1.0,
            &mut index,
            &mut generation,
        );

        assert_eq!(status, StatusCode::EntityDead);
    })
    .expect("no world is bound");
}

#[test]
fn create_position_pool_full() {
    let mut world = make_world(1);
    let e1 = spawn_with_transform(&mut world);
    let e2 = spawn_with_transform(&mut world);
    enter_world(&mut world, |_| {
        let mut index = 0u32;
        let mut generation = 0u32;
        let s1 = acacia_tween_create_position(
            ffi_entity(e1),
            1.0,
            0.0,
            0.0,
            1.0,
            &mut index,
            &mut generation,
        );
        assert_eq!(s1, StatusCode::Ok);

        let s2 = acacia_tween_create_position(
            ffi_entity(e2),
            2.0,
            0.0,
            0.0,
            1.0,
            &mut index,
            &mut generation,
        );
        assert_eq!(s2, StatusCode::PoolFull);
    })
    .expect("no world is bound");
}

#[test]
fn set_ease_invalid_handle_returns_invalid_handle() {
    let mut world = make_world(4);
    let entity = spawn_with_transform(&mut world);
    enter_world(&mut world, |_| {
        let mut index = 0u32;
        let mut generation = 0u32;
        let status = acacia_tween_create_position(
            ffi_entity(entity),
            1.0,
            0.0,
            0.0,
            1.0,
            &mut index,
            &mut generation,
        );
        assert_eq!(status, StatusCode::Ok);

        assert_eq!(acacia_tween_kill(index, generation), StatusCode::Ok);

        // Re-use stale (index, generation) -- the pool advanced the slot's
        // generation when it was freed.
        let status = acacia_tween_set_ease(index, generation, EaseKind::OutQuad as u8);
        assert_eq!(status, StatusCode::InvalidHandle);
    })
    .expect("no world is bound");
}

#[test]
fn pause_resume_kill_round_trip() {
    let mut world = make_world(4);
    let entity = spawn_with_transform(&mut world);
    enter_world(&mut world, |scope| {
        let mut index = 0u32;
        let mut generation = 0u32;
        assert_eq!(
            acacia_tween_create_position(
                ffi_entity(entity),
                10.0,
                0.0,
                0.0,
                1.0,
                &mut index,
                &mut generation,
            ),
            StatusCode::Ok
        );

        // Pause; the slot is still allocated so is_active = 1.
        assert_eq!(acacia_tween_pause(index, generation), StatusCode::Ok);
        let mut active = 99u8;
        assert_eq!(
            unsafe { acacia_tween_is_active(index, generation, &mut active) },
            StatusCode::Ok
        );
        assert_eq!(active, 1);

        // A paused tween must not advance on tick.
        let pos_before = scope.with_mut(|world| {
            world
                .get_component::<LocalTransform3D>(entity)
                .unwrap()
                .position
        });
        scope.with_mut(|world| tween_system_tick(world, 0.5));
        let pos_after_pause = scope.with_mut(|world| {
            world
                .get_component::<LocalTransform3D>(entity)
                .unwrap()
                .position
        });
        assert!(
            (pos_after_pause - pos_before).length() < EPS,
            "paused tween must not advance"
        );

        // Resume; subsequent ticks move the entity.
        assert_eq!(acacia_tween_resume(index, generation), StatusCode::Ok);
        scope.with_mut(|world| tween_system_tick(world, 0.1));
        let pos_after_resume = scope.with_mut(|world| {
            world
                .get_component::<LocalTransform3D>(entity)
                .unwrap()
                .position
        });
        assert!(pos_after_resume.x > 0.0, "resumed tween must advance");

        // Kill; the slot frees and is_active flips to 0.
        assert_eq!(acacia_tween_kill(index, generation), StatusCode::Ok);
        let mut active = 99u8;
        assert_eq!(
            unsafe { acacia_tween_is_active(index, generation, &mut active) },
            StatusCode::Ok
        );
        assert_eq!(active, 0);
    })
    .expect("no world is bound");
}

#[test]
fn complete_jumps_to_target() {
    let mut world = make_world(4);
    let entity = spawn_with_transform(&mut world);
    enter_world(&mut world, |scope| {
        let mut index = 0u32;
        let mut generation = 0u32;
        let to = Vec3::new(7.5, -2.0, 1.25);
        assert_eq!(
            acacia_tween_create_position(
                ffi_entity(entity),
                to.x,
                to.y,
                to.z,
                1.0,
                &mut index,
                &mut generation,
            ),
            StatusCode::Ok
        );

        assert_eq!(acacia_tween_complete(index, generation), StatusCode::Ok);

        let pos = scope.with_mut(|world| {
            world
                .get_component::<LocalTransform3D>(entity)
                .unwrap()
                .position
        });
        assert!(
            (pos - to).length() < EPS,
            "complete should snap to target, got {pos:?} want {to:?}"
        );

        // Slot is freed.
        let mut active = 99u8;
        assert_eq!(
            unsafe { acacia_tween_is_active(index, generation, &mut active) },
            StatusCode::Ok
        );
        assert_eq!(active, 0);
    })
    .expect("no world is bound");
}

#[test]
fn drain_completions_after_tick() {
    let mut world = make_world(4);
    let entity = spawn_with_transform(&mut world);
    enter_world(&mut world, |scope| {
        let mut index = 0u32;
        let mut generation = 0u32;
        assert_eq!(
            acacia_tween_create_position(
                ffi_entity(entity),
                1.0,
                0.0,
                0.0,
                0.01,
                &mut index,
                &mut generation,
            ),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_tween_set_ease(index, generation, EaseKind::Linear as u8),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_tween_set_on_complete(index, generation, 42),
            StatusCode::Ok
        );

        scope.with_mut(|world| tween_system_tick(world, 0.02));

        let mut buf: [TweenCompletedFfi; 4] = [TweenCompletedFfi {
            tween_id_index: 0,
            tween_id_generation: 0,
            entity: 0,
            callback_id: 0,
        }; 4];
        let mut count = 0u32;
        let status = unsafe { acacia_tween_drain_completions(buf.as_mut_ptr(), 4, &mut count) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(count, 1);
        assert_eq!(buf[0].callback_id, 42);
        let expected_entity = (entity.generation() as u64) << 32 | entity.index() as u64;
        assert_eq!(buf[0].entity, expected_entity);
        assert_eq!(buf[0].tween_id_index, index);
    })
    .expect("no world is bound");
}

#[test]
fn kill_all_for_entity_clears_pool() {
    let mut world = make_world(16);
    let a = spawn_with_transform(&mut world);
    let b = spawn_with_transform(&mut world);
    enter_world(&mut world, |scope| {
        let mut index = 0u32;
        let mut generation = 0u32;
        for _ in 0..3 {
            assert_eq!(
                acacia_tween_create_position(
                    ffi_entity(a),
                    1.0,
                    0.0,
                    0.0,
                    1.0,
                    &mut index,
                    &mut generation,
                ),
                StatusCode::Ok
            );
        }
        for _ in 0..2 {
            assert_eq!(
                acacia_tween_create_position(
                    ffi_entity(b),
                    2.0,
                    0.0,
                    0.0,
                    1.0,
                    &mut index,
                    &mut generation,
                ),
                StatusCode::Ok
            );
        }

        scope.with_mut(|world| assert_eq!(world.resource::<TweenPool>().live_count(), 5));
        assert_eq!(
            acacia_tween_kill_all_for_entity(ffi_entity(a)),
            StatusCode::Ok
        );
        scope.with_mut(|world| assert_eq!(world.resource::<TweenPool>().live_count(), 2));
    })
    .expect("no world is bound");
}

#[test]
fn active_count_matches_live() {
    let mut world = make_world(16);
    let entity = spawn_with_transform(&mut world);
    enter_world(&mut world, |_| {
        let mut index = 0u32;
        let mut generation = 0u32;
        for _ in 0..5 {
            assert_eq!(
                acacia_tween_create_position(
                    ffi_entity(entity),
                    1.0,
                    0.0,
                    0.0,
                    1.0,
                    &mut index,
                    &mut generation,
                ),
                StatusCode::Ok
            );
        }

        let mut count = 0u32;
        assert_eq!(
            unsafe { acacia_tween_active_count(&mut count) },
            StatusCode::Ok
        );
        assert_eq!(count, 5);
    })
    .expect("no world is bound");
}

#[test]
fn debug_list_round_trip() {
    let mut world = make_world(8);
    let entity = spawn_with_transform(&mut world);
    enter_world(&mut world, |_| {
        let mut indices = [0u32; 2];
        let mut generations = [0u32; 2];
        for i in 0..2 {
            assert_eq!(
                acacia_tween_create_position(
                    ffi_entity(entity),
                    (i + 1) as f32,
                    0.0,
                    0.0,
                    1.0,
                    &mut indices[i],
                    &mut generations[i],
                ),
                StatusCode::Ok
            );
        }

        let mut buf: [TweenDebugInfoFfi; 4] = [TweenDebugInfoFfi {
            index: 0,
            generation: 0,
            entity: 0,
            property: 0,
            ease_kind: 0,
            loop_mode: 0,
            state: 0,
            elapsed: 0.0,
            duration: 0.0,
            delay: 0.0,
            progress: 0.0,
        }; 4];
        let mut count = 0u32;
        let status = unsafe { acacia_tween_debug_list(buf.as_mut_ptr(), 4, &mut count) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(count, 2);

        let expected_entity = (entity.generation() as u64) << 32 | entity.index() as u64;
        for entry in &buf[..count as usize] {
            assert_eq!(entry.entity, expected_entity);
            assert!(indices.contains(&entry.index));
            assert_eq!(entry.generation, 0);
        }
    })
    .expect("no world is bound");
}

/// The domain FFI contract: the export table is complete by construction, so
/// adding a `#[unsafe(no_mangle)]` item without registering it fails here rather than
/// silently leaving the symbol outside the domain's retention story.
#[test]
fn domain_table_registers_every_no_mangle_export() {
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let unregistered = unregistered_domain_ffi_exports(&source_root, &DOMAIN_FFI_EXPORTS)
        .expect("the tween sources are readable");
    assert!(
        unregistered.is_empty(),
        "unregistered tween FFI exports: {unregistered:?}"
    );
    assert_eq!(DOMAIN_FFI_EXPORTS.domain(), "tween");
}
