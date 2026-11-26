use acacia_benchmark_support::allocations_during;
use acacia_ecs::World;
use acacia_ecs::transform3d::LocalTransform3D;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::{StatusCode, ffi::world_ptr::enter_world};
use acacia_tween::{TweenPlugin, runtime};
use acacia_tween_ffi::{
    TweenCompletedFfi, TweenIdFfi, acacia_tween_advance, acacia_tween_clip_play,
    acacia_tween_drain_completions, acacia_tween_lease_release, acacia_tween_playback_observe,
};

#[test]
fn first_managed_completion_burst_delivers_markers_and_releases_without_allocating() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("Transform");
    TweenPlugin::initialize(&mut world, 1024).unwrap();
    let e = world.spawn();
    world.add_component(e, LocalTransform3D::default());
    enter_world(&mut world, |scope| {
    struct Lease(*mut u8);
    impl Drop for Lease {
        fn drop(&mut self) {
            assert_eq!(
                // SAFETY: this wrapper owns the returned lease exclusively until Drop.
                unsafe { acacia_tween_lease_release(self.0) },
                StatusCode::Ok
            );
        }
    }
    let mut leases = Vec::with_capacity(1024);
    let settings = serde_json::json!({"ease":0,"cycles":1,"cycle_mode":0,"delay":0,"time_scale":1,"clock":2,"update_phase":0,"conflict":2});
    for index in 0..1024_u64 {
        let description = serde_json::json!({"version":1,"nodes":[
            {"kind":3,"parent":-1,"at":0,"duration":0,"settings":settings},
            {"kind":0,"parent":0,"at":0,"duration":1,"settings":settings,"target":{"entity":(u64::from(e.generation())<<32)|u64::from(e.index()),"transform":1},"value_kind":2,"to":[1,0,0,0]},
            {"kind":2,"parent":0,"at":1,"duration":0,"settings":settings,"callback":index*2+2}
        ]});
        let bytes = serde_json::to_vec(&description).unwrap();
        let mut id = TweenIdFfi::default();
        let mut lease = core::ptr::null_mut();
        // SAFETY: complete readable description and aligned writable outputs.
        unsafe {
            assert_eq!(
                acacia_tween_clip_play(bytes.as_ptr(),  bytes.len() as u32, Out::from(&mut id)),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_tween_playback_observe(
                    id.session,
                    id.index,
                    id.generation,
                    index * 2 + 1, Out::from(&mut lease)),
                StatusCode::Ok
            );
        }
        leases.push(Lease(lease));
    }
    let mut batch = [TweenCompletedFfi {
        tween_id_index: 0,
        tween_id_generation: 0,
        entity: 0,
        callback_id: 0,
        invoke: 0,
        value_kind: 0,
        value_x: 0.,
        value_y: 0.,
        value_z: 0.,
        value_w: 0.,
    }; 64];
    let mut dispositions = [0_usize; 5];
    let (_, allocations) = allocations_during(|| {
        assert_eq!(acacia_tween_advance(1., 2, 0), StatusCode::Ok);
        assert_eq!(acacia_tween_ffi::acacia_tween_dispatch(), StatusCode::Ok);
        loop {
            let mut count = 0;
            assert_eq!(
                // SAFETY: complete writable batch and aligned count storage.
                unsafe { acacia_tween_drain_completions(batch.as_mut_ptr(),  64, Out::from(&mut count)) },
                StatusCode::Ok
            );
            for record in &batch[..count as usize] {
                dispositions[record.invoke as usize] += 1;
            }
            if count == 0 {
                break;
            }
        }
    });
    assert_eq!(allocations, 0);
    assert_eq!(dispositions, [1024, 0, 1024, 0, 1024]);
    assert_eq!(scope.with_mut(|world| runtime::active_count(world)), 0);
    drop(leases);
}).unwrap();
}

#[test]
fn bridge_batch_draining_preserves_fifo_without_allocating_or_moving_the_tail() {
    use acacia_scripting_core::{StatusCode, ffi::world_ptr::enter_world};
    use acacia_tween::{CompletionQueueFfi, TweenCompletedFfiEntry};
    use acacia_tween_ffi::{TweenCompletedFfi, acacia_tween_drain_completions};
    let mut world = World::new();
    let mut queue = CompletionQueueFfi::default();
    for callback_id in 0..1024 {
        queue.pending.push_back(TweenCompletedFfiEntry {
            tween_id_index: 0,
            tween_id_generation: 0,
            entity_bits: 0,
            callback_id,
            invoke: 1,
            value_kind: 0,
            value: [0.; 4],
        });
    }
    let tail_address = &queue.pending[1023] as *const _;
    world.insert_resource(queue);
    enter_world(&mut world, |scope| {
        let mut queued = 0;
        // Initialize bridge world-borrow bookkeeping without consuming queue entries.
        assert_eq!(
            // SAFETY: zero capacity permits a null buffer; queued is writable/aligned.
            unsafe {
                acacia_tween_drain_completions(std::ptr::null_mut(), 0, Out::from(&mut queued))
            },
            StatusCode::Ok
        );
        assert_eq!(queued, 1024);
        let mut records = [TweenCompletedFfi {
            tween_id_index: 0,
            tween_id_generation: 0,
            entity: 0,
            callback_id: 0,
            invoke: 0,
            value_kind: 0,
            value_x: 0.,
            value_y: 0.,
            value_z: 0.,
            value_w: 0.,
        }; 64];
        let (_, allocations) = allocations_during(|| {
            for batch in 0..16 {
                let mut count = 0;
                assert_eq!(
                    // SAFETY: array and count provide the advertised writable, aligned storage.
                    unsafe {
                        acacia_tween_drain_completions(
                            records.as_mut_ptr(),
                            64,
                            Out::from(&mut count),
                        )
                    },
                    StatusCode::Ok
                );
                assert_eq!(count, 64);
                for (index, record) in records.iter().enumerate() {
                    assert_eq!(record.callback_id, batch * 64 + index as u64);
                }
                if batch < 15 {
                    assert_eq!(
                        scope.with_mut(|world| world
                            .resource::<CompletionQueueFfi>()
                            .pending
                            .back()
                            .unwrap() as *const _),
                        tail_address
                    );
                }
            }
        });
        assert_eq!(allocations, 0);
        assert!(scope.with_mut(|world| world.resource::<CompletionQueueFfi>().pending.is_empty()));
    })
    .unwrap();
}
