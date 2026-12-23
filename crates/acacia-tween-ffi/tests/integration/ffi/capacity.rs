use super::*;
use acacia_ffi_abi::Out;
use acacia_tween_ffi::{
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
            assert_eq!(acacia_tween_init_capacity(None), StatusCode::InvalidArgument);
            assert_eq!(acacia_tween_get_statistics(Out::null()), StatusCode::InvalidArgument);
            capacity.tweens = u32::MAX;
            assert_eq!(acacia_tween_init_capacity(Some(&capacity)), StatusCode::InvalidArgument);
            capacity.tweens = 1;
            assert_eq!(acacia_tween_init_capacity(Some(&capacity)), StatusCode::Ok);
            assert_eq!(acacia_tween_init_capacity(Some(&capacity)), StatusCode::Ok);
            capacity.callbacks = 2;
            assert_eq!(acacia_tween_init_capacity(Some(&capacity)), StatusCode::InvalidArgument);
            assert_eq!(acacia_tween_get_statistics(Out::from(&mut statistics)), StatusCode::Ok);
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
    world.register_component::<Transform3D>("Transform");
    let entity = world.spawn();
    world.add_component(entity, Transform3D::identity());
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_tween_init_capacity(Some(&capacity())), StatusCode::Ok);
        let lease = Lease::play(&position(entity), 1).unwrap();
        let mut applied = 99;
        assert_eq!(
            acacia_tween_lease_observe(0, 0, Out::from(&mut applied)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tween_lease_observe(u64::MAX, 0, Out::from(&mut applied)),
            StatusCode::InvalidHandle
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
        assert_eq!(
            acacia_tween_lease_observe(lease.0, 1, Out::from(&mut applied)),
            StatusCode::Ok
        );
        assert_eq!(applied, 0);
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

#[test]
fn capacities_the_allocator_refuses_report_allocation_and_install_nothing() {
    use acacia_benchmark_support::refusing_allocations_over;
    use acacia_tween_ffi::{acacia_tween_init, acacia_tween_last_error, ffi_types::FfiTweenError};
    let mut world = World::new();
    enter_world(&mut world, |scope| {
        let refused = TweenCapacityFfi {
            tweens: u32::MAX,
            sequences: 0,
            ..capacity()
        };
        let status = refusing_allocations_over(1 << 30, || acacia_tween_init_capacity(Some(&refused)));
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(acacia_tween_last_error(), FfiTweenError::ALLOCATION.0);
        let status = refusing_allocations_over(1 << 30, || acacia_tween_init(u32::MAX / 2));
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(acacia_tween_last_error(), FfiTweenError::ALLOCATION.0);
        assert!(scope.with_mut(|world| world.get_resource::<Tween>().is_none()));
        assert_eq!(acacia_tween_init_capacity(Some(&capacity())), StatusCode::Ok);
        assert_eq!(acacia_tween_last_error(), 255);
    })
    .unwrap();
}
