use super::*;
use acacia_tween::pool::{TweenId, TweenState};

pub(super) fn create(world: &mut World, callback: u64) -> (Entity, TweenId) {
    let entity = spawn_with_transform(world);
    let (mut index, mut generation) = (u32::MAX, u32::MAX);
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
    if callback != 0 {
        assert_eq!(
            acacia_tween_set_on_complete(index, generation, callback),
            StatusCode::Ok
        );
    }
    (entity, TweenId { index, generation })
}

#[test]
fn killing_more_tweens_than_callback_capacity_reclaims_every_reservation() {
    let mut world = make_world(2);
    let _guard = enter(&mut world);
    for callback in 1..=32 {
        let (_, id) = create(&mut world, callback);
        assert_eq!(acacia_tween_kill(id.index, id.generation), StatusCode::Ok);
        assert_eq!(world.resource::<CompletionTable>().live(), 0);
    }
}

#[test]
fn replacing_a_callback_works_when_the_reservation_table_is_full() {
    let mut world = make_world(1);
    let _guard = enter(&mut world);
    let (_, id) = create(&mut world, 7);
    assert_eq!(
        acacia_tween_set_on_complete(id.index, id.generation, 7),
        StatusCode::Ok
    );
    assert!(world.resource::<CompletionQueueFfi>().pending.is_empty());
    assert_eq!(
        acacia_tween_set_on_complete(id.index, id.generation, 8),
        StatusCode::Ok
    );
    assert_eq!(world.resource::<CompletionTable>().live(), 1);
    assert_eq!(
        acacia_tween_complete(id.index, id.generation),
        StatusCode::Ok
    );
    assert_eq!(world.resource::<CompletionTable>().live(), 0);
}

#[test]
fn missing_targets_reclaim_callbacks_even_when_paused_or_delayed() {
    for state in [TweenState::Active, TweenState::Paused, TweenState::Delayed] {
        let mut world = make_world(1);
        let _guard = enter(&mut world);
        let (entity, id) = create(&mut world, 7);
        {
            let tween = world.resource_mut::<TweenPool>().get_mut(id).unwrap();
            tween.state = state;
            tween.delay = if state == TweenState::Delayed {
                100.0
            } else {
                0.0
            };
        }
        world.despawn(entity);
        tween_system_tick(&mut world, 0.01);
        assert_eq!(world.resource::<TweenPool>().live_count(), 0, "{state:?}");
        assert_eq!(world.resource::<CompletionTable>().live(), 0, "{state:?}");
    }
}

#[test]
fn forced_completion_reports_a_destroyed_target_and_releases_its_callback() {
    let mut world = make_world(1);
    let _guard = enter(&mut world);
    let (entity, id) = create(&mut world, 7);
    world.despawn(entity);
    assert_eq!(
        acacia_tween_complete(id.index, id.generation),
        StatusCode::EntityDead
    );
    assert_eq!(world.resource::<CompletionTable>().live(), 0);
    assert_eq!(world.resource::<TweenPool>().live_count(), 0);
}

#[test]
fn completion_event_does_not_require_a_callback() {
    let mut world = make_world(1);
    let _guard = enter(&mut world);
    let (_, id) = create(&mut world, 0);
    tween_system_tick(&mut world, 1.0);
    world.swap_events();
    let events = world.read_events::<TweenCompleted>().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].tween_id, id);
    assert_eq!(events[0].callback_id, 0);
}

#[test]
fn replacement_and_kill_deliver_release_records_in_order() {
    let mut world = make_world(1);
    let _guard = enter(&mut world);
    let (_, id) = create(&mut world, 7);
    assert_eq!(
        acacia_tween_set_on_complete(id.index, id.generation, 8),
        StatusCode::Ok
    );
    assert_eq!(acacia_tween_kill(id.index, id.generation), StatusCode::Ok);
    assert_eq!(
        acacia_tween_kill(id.index, id.generation),
        StatusCode::InvalidHandle
    );
    let mut count = 0;
    assert_eq!(
        unsafe { acacia_tween_drain_completions(core::ptr::null_mut(), 0, &mut count) },
        StatusCode::Ok
    );
    assert_eq!(count, 2);
    let mut records = [TweenCompletedFfi {
        tween_id_index: 0,
        tween_id_generation: 0,
        entity: 0,
        callback_id: 0,
        invoke: 99,
    }; 2];
    assert_eq!(
        unsafe { acacia_tween_drain_completions(records.as_mut_ptr(), 2, &mut count) },
        StatusCode::Ok
    );
    assert_eq!(count, 2);
    assert_eq!(
        records.map(|record| (record.callback_id, record.invoke)),
        [(7, 0), (8, 0)]
    );
    assert!(world.resource::<CompletionQueueFfi>().pending.is_empty());
}

#[test]
fn removed_components_release_callbacks_in_all_states_and_on_complete() {
    for state in [TweenState::Active, TweenState::Paused, TweenState::Delayed] {
        for force_complete in [false, true] {
            let mut world = make_world(1);
            let _guard = enter(&mut world);
            let (entity, id) = create(&mut world, 7);
            let tween = world.resource_mut::<TweenPool>().get_mut(id).unwrap();
            tween.state = state;
            tween.delay = 100.0;
            world.remove_component::<LocalTransform3D>(entity);
            if force_complete {
                assert_eq!(
                    acacia_tween_complete(id.index, id.generation),
                    StatusCode::ComponentNotFound
                );
            } else {
                tween_system_tick(&mut world, 0.01);
            }
            assert_eq!(world.resource::<CompletionTable>().live(), 0);
            assert_eq!(world.resource::<TweenPool>().live_count(), 0);
            assert_eq!(world.resource::<CompletionQueueFfi>().pending[0].invoke, 0);
        }
    }
}

#[test]
fn kill_all_releases_every_matching_callback_once() {
    let mut world = make_world(4);
    let _guard = enter(&mut world);
    let (entity, _) = create(&mut world, 7);
    let (other, _) = create(&mut world, 8);
    assert_eq!(
        acacia_tween_kill_all_for_entity(ffi_entity(entity)),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_tween_kill_all_for_entity(ffi_entity(entity)),
        StatusCode::Ok
    );
    assert_eq!(world.resource::<CompletionTable>().live(), 1);
    assert_eq!(
        acacia_tween_kill_all_for_entity(ffi_entity(other)),
        StatusCode::Ok
    );
    assert_eq!(world.resource::<CompletionTable>().live(), 0);
    assert_eq!(world.resource::<CompletionQueueFfi>().pending.len(), 2);
    assert!(
        world
            .resource::<CompletionQueueFfi>()
            .pending
            .iter()
            .all(|entry| entry.invoke == 0)
    );
}
