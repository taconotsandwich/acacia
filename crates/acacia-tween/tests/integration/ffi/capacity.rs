use super::*;
#[cfg(feature = "ffi")]
use acacia_scripting_core::abi::Out;
use acacia_tween::ffi::{
    TweenCapacityFfi, TweenStatisticsFfi, acacia_tween_dispatch, acacia_tween_get_statistics,
    acacia_tween_init_capacity, acacia_tween_lease_observe,
};

fn capacity() -> TweenCapacityFfi {
    TweenCapacityFfi {
        tweens: 1,
        sequences: 1,
        timeline_nodes: 8,
        callbacks: 1,
        pending_notifications: 4,
    }
}

#[test]
fn raw_capacity_and_statistics_validate_pointers_and_configuration() {
    let mut world = World::new();
    enter_world(&mut world, |_scope| {
        let mut capacity = capacity();
        let mut statistics = core::mem::MaybeUninit::<TweenStatisticsFfi>::uninit();
        // SAFETY: null is an intentionally rejected input; other pointers refer to live aligned storage.
        unsafe {
            assert_eq!(
                acacia_tween_init_capacity(None),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_tween_get_statistics(Out::null()),
                StatusCode::InvalidArgument
            );
            capacity.tweens = u32::MAX;
            assert_eq!(
                acacia_tween_init_capacity(Some(&capacity)),
                StatusCode::InvalidArgument
            );
            capacity.tweens = 1;
            assert_eq!(acacia_tween_init_capacity(Some(&capacity)), StatusCode::Ok);
            assert_eq!(acacia_tween_init_capacity(Some(&capacity)), StatusCode::Ok);
            capacity.callbacks = 2;
            assert_eq!(
                acacia_tween_init_capacity(Some(&capacity)),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_tween_get_statistics(Out::from(&mut statistics)),
                StatusCode::Ok
            );
            let statistics = statistics.assume_init();
            assert_eq!(statistics.reserved_callbacks, 0);
            assert_eq!(statistics.pending_notifications, 0);
        }
    })
    .unwrap();
}

#[test]
fn managed_handler_reservation_reuses_full_slot_and_stops_after_dispatch() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("Transform");
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());
    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_tween_init_capacity(Some(&capacity())),
            StatusCode::Ok
        );
        let lease = Lease::play(&position(entity), 1).unwrap();
        let mut applied = 99;
        // SAFETY: lease is retained and the byte output is writable.
        unsafe {
            assert_eq!(
                acacia_tween_lease_observe(core::ptr::null(), 0, Out::from(&mut applied)),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_tween_lease_observe(lease.0, 2, Out::from(&mut applied)),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_tween_lease_observe(lease.0, 0, Out::from(&mut applied)),
                StatusCode::Ok
            );
            assert_eq!(applied, 1);
            assert_eq!(
                acacia_tween_lease_observe(lease.0, 0, Out::from(&mut applied)),
                StatusCode::Ok
            );
            assert_eq!(applied, 1);
            assert_eq!(
                acacia_tween_lease_observe(lease.0, 1, Out::from(&mut applied)),
                StatusCode::PoolFull
            );
            assert_eq!(applied, 0);
        }
        assert_eq!(
            scope
                .with_mut(|world| TweenPlugin::get_statistics(world))
                .reserved_callbacks,
            1
        );
        assert_eq!(lease.control(4, 0.), StatusCode::Ok);
        assert_eq!(acacia_tween_dispatch(), StatusCode::Ok);
        assert_eq!(
            scope
                .with_mut(|world| TweenPlugin::get_statistics(world))
                .reserved_callbacks,
            0
        );
        assert_eq!(
            scope
                .with_mut(|world| TweenPlugin::get_statistics(world))
                .pending_notifications,
            1
        );
        // SAFETY: the retired lease remains retained; registration must be ignored.
        unsafe {
            assert_eq!(
                acacia_tween_lease_observe(lease.0, 1, Out::from(&mut applied)),
                StatusCode::Ok
            );
            assert_eq!(applied, 0);
        }
        assert_eq!(drain().len(), 1);
        assert_eq!(
            scope
                .with_mut(|world| TweenPlugin::get_statistics(world))
                .pending_notifications,
            0
        );
    })
    .unwrap();
}
