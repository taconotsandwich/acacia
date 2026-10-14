use super::*;
use acacia_tween::ffi::acacia_tween_reset;
use acacia_tween::{TweenOutcome, TweenTerminated};

#[test]
fn initialization_preserves_existing_playbacks_and_callbacks() {
    let mut world = make_world(4);
    let _guard = enter(&mut world);
    let (_, id) = super::lifecycle::create(&mut world, 7);
    assert_eq!(acacia_tween_init(128), StatusCode::Ok);
    assert_eq!(world.resource::<TweenPool>().capacity(), 4);
    assert_eq!(world.resource::<CompletionTable>().live(), 1);
    assert!(world.resource::<TweenPool>().get(id).is_some());
}

#[test]
fn reset_releases_active_and_pending_callbacks_and_preserves_generations() {
    let mut world = make_world(4);
    let _guard = enter(&mut world);
    let (_, finished) = super::lifecycle::create(&mut world, 7);
    let (_, active) = super::lifecycle::create(&mut world, 8);
    assert_eq!(
        acacia_tween_complete(finished.index, finished.generation),
        StatusCode::Ok
    );
    assert_eq!(acacia_tween_reset(), StatusCode::Ok);
    assert_eq!(world.resource::<TweenPool>().live_count(), 0);
    assert_eq!(world.resource::<CompletionTable>().live(), 0);
    let queue = world.resource::<CompletionQueueFfi>();
    assert_eq!(queue.pending.len(), 2);
    assert!(queue.pending.iter().all(|record| record.invoke == 0));
    drop(queue);
    world.swap_events();
    assert!(
        world
            .read_events::<TweenTerminated>()
            .unwrap()
            .iter()
            .any(|event| event.tween_id == active && event.outcome == TweenOutcome::SessionReset)
    );
    let (_, fresh) = super::lifecycle::create(&mut world, 9);
    assert_ne!(fresh, active);
    assert!(world.resource::<TweenPool>().get(active).is_none());
    assert_eq!(acacia_tween_reset(), StatusCode::Ok);
}

#[test]
fn smallest_pool_has_a_callback_slot_and_zero_capacity_is_rejected() {
    let mut world = World::new();
    let _guard = enter(&mut world);
    assert_eq!(acacia_tween_init(0), StatusCode::InvalidArgument);
    assert_eq!(acacia_tween_init(1), StatusCode::Ok);
    assert_eq!(world.resource::<CompletionTable>().capacity(), 1);
}
