use super::*;
use acacia_tween::ffi::{
    TweenSnapshotFfi, acacia_tween_clip_play, acacia_tween_lease_control,
    acacia_tween_lease_release, acacia_tween_lease_snapshot,
};
use core::{mem::MaybeUninit, ptr};

fn delay() -> serde_json::Value {
    serde_json::json!({"version":1,"nodes":[{"parent":-1,"at":0,"kind":1,"duration":1,
        "settings":{"ease":0,"cycles":1,"cycle_mode":0,"delay":0,"time_scale":1,
        "clock":2,"update_phase":0,"conflict":0}}]})
}

#[test]
fn lease_retains_terminal_state_after_its_world_is_destroyed() {
    let mut world = make_world(1);
    let guard = enter(&mut world);
    let bytes = serde_json::to_vec(&delay()).unwrap();
    let mut lease = ptr::null_mut();
    // SAFETY: bytes and output remain valid for the complete call.
    assert_eq!(
        unsafe { acacia_tween_clip_play(bytes.as_ptr(), bytes.len() as u32, 1, &mut lease) },
        StatusCode::Ok
    );
    assert!(!lease.is_null());
    drop(guard);
    drop(world);
    let mut snapshot = MaybeUninit::<TweenSnapshotFfi>::uninit();
    // SAFETY: owned Arc lease has not been released; output is writable and aligned.
    assert_eq!(
        unsafe { acacia_tween_lease_snapshot(lease, snapshot.as_mut_ptr()) },
        StatusCode::Ok
    );
    // SAFETY: successful snapshot call initialized every field.
    let snapshot = unsafe { snapshot.assume_init() };
    assert_eq!(
        snapshot.outcome,
        acacia_tween::TweenOutcome::SessionReset as u8
    );
    // SAFETY: transfers the one owned reference exactly once, without an active world.
    assert_eq!(unsafe { acacia_tween_lease_release(lease) }, StatusCode::Ok);
}

#[test]
fn malformed_wire_and_null_lease_operations_are_rejected_without_ownership_transfer() {
    let mut world = make_world(1);
    let _guard = enter(&mut world);
    for mutate in [
        |v: &mut serde_json::Value| {
            v["version"] = 2.into();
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
        let mut lease = ptr::null_mut();
        // SAFETY: complete input and output buffers live through the call.
        assert_eq!(
            unsafe { acacia_tween_clip_play(bytes.as_ptr(), bytes.len() as u32, 1, &mut lease) },
            StatusCode::InvalidArgument
        );
        assert!(lease.is_null());
    }
    // SAFETY: null arguments are explicitly accepted for validation/release.
    unsafe {
        assert_eq!(
            acacia_tween_lease_snapshot(ptr::null(), ptr::null_mut()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tween_lease_control(ptr::null(), 0, 0.0),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_tween_lease_release(ptr::null_mut()), StatusCode::Ok);
    }
}

#[test]
fn malformed_channel_masks_and_value_types_are_rejected_before_playback() {
    let mut world = make_world(4);
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());
    let _guard = enter(&mut world);
    for (mask, source_kind, value_kind) in [(0, 2, 0), (8, 2, 0), (5, 2, 0), (1, 0, 0), (1, 2, 2)] {
        let mut wire = delay();
        let node = &mut wire["nodes"][0];
        node["kind"] = 0.into();
        node["value_kind"] = value_kind.into();
        node["to"] = serde_json::json!([10, 0, 0, 0]);
        node["target"] = serde_json::json!({
            "source": {"entity": ffi_entity(entity).0, "transform": 1},
            "source_kind": source_kind, "mask": mask,
        });
        let bytes = serde_json::to_vec(&wire).unwrap();
        let mut lease = ptr::null_mut();
        // SAFETY: the complete input/output buffers live through this call.
        assert_eq!(
            unsafe { acacia_tween_clip_play(bytes.as_ptr(), bytes.len() as u32, 1, &mut lease) },
            StatusCode::InvalidArgument
        );
        assert!(lease.is_null());
    }
}

#[test]
fn snapshot_copy_supports_chunks_and_checks_pointer_contracts() {
    use acacia_tween::ffi::acacia_tween_copy_snapshots;
    let mut world = make_world(4);
    let _guard = enter(&mut world);
    let first = Lease::play(&delay(), 1).unwrap();
    let second = Lease::play(&delay(), 2).unwrap();
    let mut output = MaybeUninit::<TweenSnapshotFfi>::uninit();
    let mut count = 99;
    // SAFETY: outputs are aligned writable disjoint storage; invalid null inputs
    // below must be rejected before dereference.
    unsafe {
        assert_eq!(
            acacia_tween_copy_snapshots(0, ptr::null_mut(), 0, &mut count),
            StatusCode::Ok
        );
        assert_eq!(count, 0);
        assert_eq!(
            acacia_tween_copy_snapshots(0, ptr::null_mut(), 1, &mut count),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tween_copy_snapshots(0, output.as_mut_ptr(), 1, ptr::null_mut()),
            StatusCode::InvalidArgument
        );
        for (offset, lease) in [(0, &first), (1, &second)] {
            assert_eq!(
                acacia_tween_copy_snapshots(offset, output.as_mut_ptr(), 1, &mut count),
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
            acacia_tween_copy_snapshots(u32::MAX, output.as_mut_ptr(), 1, &mut count),
            StatusCode::Ok
        );
        assert_eq!(count, 0);
    }
}
