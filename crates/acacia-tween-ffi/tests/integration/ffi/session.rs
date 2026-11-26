use super::*;
use acacia_tween::TweenOutcome;
use acacia_tween_ffi::{acacia_tween_init, acacia_tween_reset};

#[test]
fn initialization_preserves_active_playback_and_pending_observers() {
    let mut world = make_world(4);
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());
    enter_world(&mut world, |scope| {
        let lease = Lease::play(&position(entity), 1).unwrap();
        assert_eq!(acacia_tween_init(4), StatusCode::Ok);
        assert_eq!(lease.snapshot().outcome, 255);
        assert_eq!(
            scope.with_mut(|world| world.resource::<TweenRuntime>().capacity()),
            8
        );
        assert_eq!(lease.control(4, 0.0), StatusCode::Ok);
        assert_eq!(drain().len(), 1);
        assert_eq!(acacia_tween_init(0), StatusCode::InvalidArgument);
    })
    .unwrap();
}

#[test]
fn reset_suppresses_pending_success_and_retains_stale_lease_results() {
    let mut world = make_world(2);
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());
    enter_world(&mut world, |_scope| {
        let complete = Lease::play(&position(entity), 1).unwrap();
        assert_eq!(complete.control(4, 0.0), StatusCode::Ok);
        let active = Lease::play(&position(entity), 2).unwrap();
        assert_eq!(acacia_tween_reset(), StatusCode::Ok);
        assert_eq!(active.snapshot().outcome, TweenOutcome::SessionReset as u8);
        assert_eq!(complete.snapshot().outcome, TweenOutcome::Completed as u8);
        let records = drain();
        assert_eq!(records.len(), 2);
        assert_eq!(
            records.iter().find(|r| r.callback_id == 1).unwrap().invoke,
            3
        );
        assert_eq!(
            records.iter().find(|r| r.callback_id == 2).unwrap().invoke,
            4
        );
        let fresh = Lease::play(&position(entity), 3).unwrap();
        assert_eq!(active.control(2, 0.0), StatusCode::Ok);
        assert_eq!(fresh.snapshot().outcome, 255);
        assert_ne!(fresh.snapshot().session, active.snapshot().session);
    })
    .unwrap();
}
