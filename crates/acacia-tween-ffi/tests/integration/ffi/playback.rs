use super::*;
use acacia_scripting_core::abi::Out;
use acacia_tween_ffi::{
    TweenSnapshotFfi, acacia_tween_clip_play, acacia_tween_lease_control, acacia_tween_lease_release,
    acacia_tween_lease_snapshot, acacia_tween_playback_control, acacia_tween_playback_observe,
    acacia_tween_playback_snapshot,
};
use core::{mem::MaybeUninit, ptr};

fn delay() -> serde_json::Value {
    serde_json::json!({"version": acacia_tween::wire::TWEEN_CLIP_VERSION,
        "nodes":[{"parent":-1,"at":0,"kind":1,"duration":1,
        "settings":{"ease":"Linear","cycles":1,"cycle_mode":0,"delay":0,"time_scale":1,
        "clock":2,"update_phase":0,"conflict":0}}]})
}

#[test]
fn lease_retains_terminal_state_after_its_world_is_destroyed() {
    let mut world = make_world(1);
    let (lease,) = enter_world(&mut world, |_scope| {
        let bytes = serde_json::to_vec(&delay()).unwrap();
        let mut id = TweenIdFfi::default();
        let mut lease = 0_u64;
        // SAFETY: bytes and output remain valid for the complete call.
        unsafe {
            assert_eq!(
                acacia_tween_clip_play(bytes.as_ptr(), bytes.len() as u32, Out::from(&mut id)),
                StatusCode::Ok
            );
        }
        assert_eq!(
            acacia_tween_playback_observe(id.session, id.index, id.generation, 1, Out::from(&mut lease)),
            StatusCode::Ok
        );
        assert_ne!(lease, 0);

        (lease,)
    })
    .unwrap();

    drop(world);
    let mut snapshot = MaybeUninit::<TweenSnapshotFfi>::uninit();
    assert_eq!(
        acacia_tween_lease_snapshot(lease, Out::from(&mut snapshot)),
        StatusCode::Ok
    );
    // SAFETY: successful snapshot call initialized every field.
    let snapshot = unsafe { snapshot.assume_init() };
    assert_eq!(snapshot.outcome, acacia_tween::TweenOutcome::SessionReset as u8);
    assert_eq!(acacia_tween_lease_release(lease), StatusCode::Ok);
    assert_eq!(acacia_tween_lease_release(lease), StatusCode::InvalidHandle);
    assert_eq!(
        acacia_tween_lease_snapshot(lease, Out::from(&mut MaybeUninit::<TweenSnapshotFfi>::uninit())),
        StatusCode::InvalidHandle
    );
}

#[test]
fn malformed_wire_and_null_lease_operations_are_rejected_without_ownership_transfer() {
    let mut world = make_world(1);
    enter_world(&mut world, |_scope| {
        for mutate in [
            |v: &mut serde_json::Value| {
                v["version"] = 1.into();
            },
            |v: &mut serde_json::Value| {
                v["nodes"][0]["parent"] = 0.into();
            },
            |v: &mut serde_json::Value| {
                v["nodes"][0]["settings"]["delay"] = (-1).into();
            },
            |v: &mut serde_json::Value| {
                v["nodes"][0]["settings"]["clock"] = 99.into();
            },
        ] {
            let mut wire = delay();
            mutate(&mut wire);
            let bytes = serde_json::to_vec(&wire).unwrap();
            let mut id = TweenIdFfi::default();
            assert_eq!(
                // SAFETY: complete input and output buffers live through the call.
                unsafe { acacia_tween_clip_play(bytes.as_ptr(), bytes.len() as u32, Out::from(&mut id)) },
                StatusCode::InvalidArgument
            );
            assert_eq!(id, TweenIdFfi::default());
        }
        let mut snapshot = MaybeUninit::<TweenSnapshotFfi>::uninit();
        assert_eq!(acacia_tween_lease_snapshot(0, Out::null()), StatusCode::InvalidArgument);
        assert_eq!(
            acacia_tween_lease_snapshot(0, Out::from(&mut snapshot)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tween_lease_snapshot(u64::MAX, Out::from(&mut snapshot)),
            StatusCode::InvalidHandle
        );
        assert_eq!(acacia_tween_lease_control(0, 7), StatusCode::InvalidArgument);
        assert_eq!(acacia_tween_lease_control(u64::MAX, 7), StatusCode::InvalidHandle);
        assert_eq!(acacia_tween_lease_release(0), StatusCode::InvalidArgument);
        assert_eq!(acacia_tween_lease_release(u64::MAX), StatusCode::InvalidHandle);
    })
    .unwrap();
}

#[test]
fn malformed_channel_masks_and_value_types_are_rejected_before_playback() {
    let mut world = make_world(4);
    let entity = world.spawn();
    world.add_component(entity, Transform3D::identity());
    enter_world(&mut world, |_scope| {
        for (mask, source_shape, to) in [
            (0, "vec3", serde_json::json!({"float": 10})),
            (8, "vec3", serde_json::json!({"float": 10})),
            (5, "vec3", serde_json::json!({"float": 10})),
            (1, "float", serde_json::json!({"float": 10})),
            (1, "vec3", serde_json::json!({"vec3": [10, 0, 0]})),
        ] {
            let mut wire = delay();
            let node = &mut wire["nodes"][0];
            node["kind"] = 0.into();
            node["to"] = to;
            node["target"] = serde_json::json!({
                "source": {"entity": ffi_entity(entity).0, "transform": 1},
                "source_shape": source_shape, "mask": mask,
            });
            let bytes = serde_json::to_vec(&wire).unwrap();
            let mut id = TweenIdFfi::default();
            assert_eq!(
                // SAFETY: the complete input/output buffers live through this call.
                unsafe { acacia_tween_clip_play(bytes.as_ptr(), bytes.len() as u32, Out::from(&mut id)) },
                StatusCode::InvalidArgument
            );
            assert_eq!(id, TweenIdFfi::default());
        }
    })
    .unwrap();
}

fn read(id: TweenIdFfi) -> Option<TweenSnapshotFfi> {
    let mut output = MaybeUninit::<TweenSnapshotFfi>::uninit();
    let mut found = 9;
    assert_eq!(
        acacia_tween_playback_snapshot(
            id.session,
            id.index,
            id.generation,
            Out::from(&mut output),
            Out::from(&mut found),
        ),
        StatusCode::Ok
    );
    // SAFETY: a successful call that reports found initialized every field.
    (found != 0).then(|| unsafe { output.assume_init() })
}

fn play_unobserved() -> TweenIdFfi {
    let bytes = serde_json::to_vec(&delay()).unwrap();
    let mut id = TweenIdFfi::default();
    assert_eq!(
        // SAFETY: bytes and output remain valid for the complete call.
        unsafe { acacia_tween_clip_play(bytes.as_ptr(), bytes.len() as u32, Out::from(&mut id)) },
        StatusCode::Ok
    );
    id
}

#[test]
fn unobserved_playback_is_addressed_by_identity_and_delivers_no_managed_record() {
    let mut world = make_world(4);
    enter_world(&mut world, |_scope| {
        let id = play_unobserved();
        assert_eq!(read(id).unwrap().outcome, 255);
        assert_eq!(
            acacia_tween_playback_control(id.session, id.index, id.generation, 2, 0.),
            StatusCode::Ok
        );
        assert!(read(id).is_none());
        assert!(drain().is_empty());
        assert_eq!(
            acacia_tween_playback_control(id.session, id.index, id.generation, 2, 0.),
            StatusCode::Ok
        );
        let mut lease = 0_u64;
        assert_eq!(
            acacia_tween_playback_observe(id.session, id.index, id.generation, 1, Out::from(&mut lease)),
            StatusCode::Ok
        );
        assert_eq!(lease, 0);
    })
    .unwrap();
}

#[test]
fn identity_entry_points_reject_bad_arguments_and_invalid_identities() {
    let mut world = make_world(4);
    let (id, _lease, mut output, mut found) = enter_world(&mut world, |_scope| {
        let id = play_unobserved();
        let mut lease = 0_u64;
        let mut output = MaybeUninit::<TweenSnapshotFfi>::uninit();
        let mut found = 0;
        // SAFETY: invalid arguments must be rejected before any dereference, and the
        // valid outputs are aligned writable storage for each call.
        assert_eq!(
            acacia_tween_playback_snapshot(1, 0, 0, Out::null(), Out::from(&mut found)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tween_playback_snapshot(1, 0, 0, Out::from(&mut output), Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tween_playback_observe(id.session, id.index, id.generation, 0, Out::from(&mut lease)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tween_playback_observe(id.session, id.index, id.generation, 1, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tween_playback_observe(0, 0, 0, 1, Out::from(&mut lease)),
            StatusCode::InvalidHandle
        );
        assert_eq!(
            acacia_tween_playback_control(id.session, id.index, id.generation, 7, 0.),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_tween_playback_control(0, 0, 0, 2, 0.), StatusCode::InvalidHandle);

        (id, lease, output, found)
    })
    .unwrap();

    assert_eq!(
        acacia_tween_playback_snapshot(
            id.session,
            id.index,
            id.generation,
            Out::from(&mut output),
            Out::from(&mut found),
        ),
        StatusCode::InternalError
    );
}

#[test]
fn a_playback_accepts_one_managed_observer() {
    let mut world = make_world(4);
    enter_world(&mut world, |_scope| {
        let id = play_unobserved();
        let lease = Lease::observe(id, 41);
        let mut second = 0_u64;
        assert_eq!(
            acacia_tween_playback_observe(id.session, id.index, id.generation, 42, Out::from(&mut second)),
            StatusCode::InvalidArgument
        );
        assert_eq!(second, 0);
        assert_eq!(lease.control(2, 0.), StatusCode::Ok);
        let records = drain();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].callback_id, 41);
        assert_eq!(acacia_tween_lease_control(lease.0, 2), StatusCode::InvalidArgument);
    })
    .unwrap();
}

#[test]
fn snapshot_copy_supports_chunks_and_checks_pointer_contracts() {
    use acacia_tween_ffi::acacia_tween_copy_snapshots;
    let mut world = make_world(4);
    enter_world(&mut world, |_scope| {
        let first = Lease::play(&delay(), 1).unwrap();
        let second = Lease::play(&delay(), 2).unwrap();
        let mut output = MaybeUninit::<TweenSnapshotFfi>::uninit();
        let mut count = 99;
        // SAFETY: outputs are aligned writable disjoint storage; invalid null inputs
        // below must be rejected before dereference.
        unsafe {
            assert_eq!(
                acacia_tween_copy_snapshots(0, ptr::null_mut(), 0, Out::from(&mut count)),
                StatusCode::Ok
            );
            assert_eq!(count, 0);
            assert_eq!(
                acacia_tween_copy_snapshots(0, ptr::null_mut(), 1, Out::from(&mut count)),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_tween_copy_snapshots(0, output.as_mut_ptr(), 1, Out::null()),
                StatusCode::InvalidArgument
            );
            for (offset, lease) in [(0, &first), (1, &second)] {
                assert_eq!(
                    acacia_tween_copy_snapshots(offset, output.as_mut_ptr(), 1, Out::from(&mut count)),
                    StatusCode::Ok
                );
                assert_eq!(count, 1);
                assert_eq!(output.assume_init().index, lease.snapshot().index);
                assert_eq!(
                    output.assume_init().state,
                    acacia_tween::TweenPlaybackState::Pending as u8
                );
            }
            assert_eq!(
                acacia_tween_copy_snapshots(u32::MAX, output.as_mut_ptr(), 1, Out::from(&mut count)),
                StatusCode::Ok
            );
            assert_eq!(count, 0);
        }
    })
    .unwrap();
}
