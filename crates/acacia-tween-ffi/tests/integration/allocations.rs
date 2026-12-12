use acacia_benchmark_support::allocations_during;
use acacia_ecs::World;
use acacia_ecs::transform3d::LocalTransform3D;
use acacia_events::{
    DRAIN_FLAG_ADVANCE_CURSOR, EngineEventQueue, EventBlock, EventDraft, EventId, EventPhase, FfiEngineEvent,
    FfiEngineEventBatchInfo,
};
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::{
    StatusCode,
    ffi::{events::acacia_events_drain, world_ptr::enter_world},
};
use acacia_tween::{TweenPlugin, runtime};
use acacia_tween_ffi::{
    TweenIdFfi, acacia_tween_advance, acacia_tween_clip_play, acacia_tween_lease_release, acacia_tween_playback_observe,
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
    let settings = serde_json::json!({"ease":"Linear","cycles":1,"cycle_mode":0,"delay":0,"time_scale":1,"clock":2,"update_phase":0,"conflict":2});
    for index in 0..1024_u64 {
        let description = serde_json::json!({"version": acacia_tween::wire::TWEEN_CLIP_VERSION,
        "nodes":[
            {"kind":3,"parent":-1,"at":0,"duration":0,"settings":settings},
            {"kind":0,"parent":0,"at":0,"duration":1,"settings":settings,"target":{"entity":(u64::from(e.generation())<<32)|u64::from(e.index()),"transform":1},"to":{"vec3":[1,0,0]}},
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
    let mut batch = [FfiEngineEvent::default(); 64];
    let mut dispositions = [0_usize; 5];
    let (_, allocations) = allocations_during(|| {
        assert_eq!(acacia_tween_advance(1., 2, 0), StatusCode::Ok);
        assert_eq!(acacia_tween_ffi::acacia_tween_dispatch(), StatusCode::Ok);
        loop {
            let mut info = FfiEngineEventBatchInfo::default();
            assert_eq!(
                // SAFETY: complete writable batch and aligned info storage.
                unsafe {
                    acacia_events_drain(
                        EventBlock::TWEEN_MASK,
                        0,
                        0,
                        DRAIN_FLAG_ADVANCE_CURSOR,
                        batch.as_mut_ptr(),
                        64,
                        std::ptr::null_mut(),
                        0,
                        Out::from(&mut info),
                    )
                },
                StatusCode::Ok
            );
            for record in &batch[..info.read_count as usize] {
                if matches!(
                    EventId(record.event_id),
                    EventId::TWEEN_CALLBACK | EventId::TWEEN_OUTPUT | EventId::TWEEN_RELEASE | EventId::TWEEN_OBSERVER
                ) {
                    dispositions[record.u32_0 as usize] += 1;
                }
            }
            if info.read_count == 0 {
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
    let mut world = World::new();
    let mut queue = EngineEventQueue::new();
    queue.reserve_records(1024);
    for callback_id in 0..1024 {
        let mut draft = EventDraft::new(EventId::TWEEN_CALLBACK, EventPhase::End);
        draft.subject_u64 = callback_id;
        draft.u32_0 = 2;
        assert!(queue.push(draft).is_some());
    }
    world.insert_resource(queue);
    enter_world(&mut world, |scope| {
        let mut probe = FfiEngineEventBatchInfo::default();
        assert_eq!(
            // SAFETY: zero capacity permits null buffers; info is writable/aligned.
            unsafe {
                acacia_events_drain(
                    EventBlock::TWEEN_MASK,
                    0,
                    0,
                    0,
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    0,
                    Out::from(&mut probe),
                )
            },
            StatusCode::Ok
        );
        assert_eq!(probe.total_available, 1024);
        let mut records = [FfiEngineEvent::default(); 64];
        let (_, allocations) = allocations_during(|| {
            for batch in 0..16 {
                let mut info = FfiEngineEventBatchInfo::default();
                assert_eq!(
                    // SAFETY: array and info provide writable, aligned storage.
                    unsafe {
                        acacia_events_drain(
                            EventBlock::TWEEN_MASK,
                            0,
                            0,
                            DRAIN_FLAG_ADVANCE_CURSOR,
                            records.as_mut_ptr(),
                            64,
                            std::ptr::null_mut(),
                            0,
                            Out::from(&mut info),
                        )
                    },
                    StatusCode::Ok
                );
                assert_eq!(info.read_count, 64);
                for (index, record) in records.iter().enumerate() {
                    assert_eq!(record.subject_u64, batch * 64 + index as u64);
                }
            }
        });
        assert_eq!(allocations, 0);
        assert_eq!(
            scope.with_mut(|world| world.resource::<EngineEventQueue>().unread_len(EventBlock::TWEEN_MASK)),
            0
        );
    })
    .unwrap();
}
