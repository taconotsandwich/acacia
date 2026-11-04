use super::*;
use acacia_ecs::transform3d::LocalTransform3D;
use acacia_scripting_core::{
    StatusCode,
    ffi::world_ptr::{clear_world_ptr, set_world_ptr},
};
use acacia_tween::ffi::{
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
    assert!(set_world_ptr(&mut world));
    struct Clear;
    impl Drop for Clear {
        fn drop(&mut self) {
            clear_world_ptr();
        }
    }
    let _clear = Clear;
    struct Lease(*mut u8);
    impl Drop for Lease {
        fn drop(&mut self) {
            // SAFETY: this wrapper owns the returned lease exclusively until Drop.
            assert_eq!(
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
                acacia_tween_clip_play(bytes.as_ptr(), bytes.len() as u32, &mut id),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_tween_playback_observe(
                    id.session,
                    id.index,
                    id.generation,
                    index * 2 + 1,
                    &mut lease,
                ),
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
        assert_eq!(acacia_tween::ffi::acacia_tween_dispatch(), StatusCode::Ok);
        loop {
            let mut count = 0;
            // SAFETY: complete writable batch and aligned count storage.
            assert_eq!(
                unsafe { acacia_tween_drain_completions(batch.as_mut_ptr(), 64, &mut count) },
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
    assert_eq!(runtime::active_count(&world), 0);
    drop(leases);
}
