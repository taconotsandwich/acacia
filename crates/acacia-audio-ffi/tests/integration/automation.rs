use acacia_audio::AudioCommand;
use acacia_audio_ffi::ffi_types::{FfiAudioAutomationPoint, FfiAudioAutomationTarget};
use acacia_audio_ffi::*;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::support::{audio_world_with_queue_capacity, make_audio_handle, play};

/// Schedule `points` on a target, writing the new handle to `out_id`.
fn schedule(
    target: u8,
    owner: u32,
    points: &[FfiAudioAutomationPoint],
    out_id: Out<'_, u64>,
) -> StatusCode {
    // SAFETY: `points` holds `points.len()` readable elements.
    unsafe {
        acacia_audio_automation_schedule(
            Some(&ffi_target(target, owner)),
            points.as_ptr(),
            points.len() as i32,
            out_id,
        )
    }
}

/// Replace a handle's points with `points`.
fn replace(target: u8, owner: u32, id: u64, points: &[FfiAudioAutomationPoint]) -> StatusCode {
    // SAFETY: `points` holds `points.len()` readable elements.
    unsafe {
        acacia_audio_automation_replace(
            Some(&ffi_target(target, owner)),
            id,
            points.as_ptr(),
            points.len() as i32,
        )
    }
}

/// Copy a handle's points into `out` when they fit; the point count or -1.
fn get(target: u8, owner: u32, id: u64, out: &mut [FfiAudioAutomationPoint]) -> i32 {
    // SAFETY: `out` holds `out.len()` writable elements.
    unsafe {
        acacia_audio_automation_get_points(
            Some(&ffi_target(target, owner)),
            id,
            out.as_mut_ptr(),
            out.len() as i32,
        )
    }
}

/// A handle's point count, queried with a null buffer, or -1.
fn count(target: u8, owner: u32, id: u64) -> i32 {
    // SAFETY: a null buffer is never written.
    unsafe {
        acacia_audio_automation_get_points(
            Some(&ffi_target(target, owner)),
            id,
            std::ptr::null_mut(),
            0,
        )
    }
}

fn ffi_target(kind: u8, owner: u32) -> FfiAudioAutomationTarget {
    FfiAudioAutomationTarget {
        generation: 0,
        owner,
        destination: 0,
        slot: 0,
        index: 0,
        kind,
        tap: 0,
    }
}

fn point(dsp_sample: u64, value: f32, shape: u8) -> FfiAudioAutomationPoint {
    FfiAudioAutomationPoint {
        dsp_sample,
        value,
        shape,
    }
}

#[test]
fn automation_cross_ffi_and_queue_rejection_preserves_the_curve() {
    let (mut world, rx) = audio_world_with_queue_capacity(1);
    enter_world(&mut world, |_| {
        let voice = play(make_audio_handle(), None).expect("the voice plays");
        rx.recv().unwrap();
        for (target, id) in [(0, voice), (1, voice), (2, 0)] {
            let points = [point(1 << 40, 0.5, 0), point((1 << 40) + 32, 1.0, 3)];
            let mut handle = 0;
            assert_eq!(
                schedule(target, id, &points, Out::from(&mut handle)),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_audio_automation_add_point(
                    Some(&ffi_target(target, id)),
                    handle,
                    (1 << 40) + 16,
                    0.2,
                    1
                ),
                StatusCode::PoolFull
            );
            let curve = match rx.recv().unwrap() {
                AudioCommand::SetAutomation { curve, .. } => curve,
                command => panic!("unexpected {command:?}"),
            };
            assert_eq!(curve.value_at((1 << 40) + 16).unwrap(), 0.75);
            let mut out = [point(0, 0.0, 0); 3];
            assert_eq!(get(target, id, handle, &mut out[..1]), 2);
            assert_eq!(out[0].dsp_sample, 0);
            assert_eq!(get(target, id, handle, &mut out), 2);
            assert_eq!(out[1].dsp_sample, points[1].dsp_sample);
            assert_eq!(out[1].shape, 3);
            assert_eq!(
                acacia_audio_automation_add_point(
                    Some(&ffi_target(target, id)),
                    handle,
                    points[0].dsp_sample,
                    0.25,
                    2
                ),
                StatusCode::Ok
            );
            rx.recv().unwrap();
            assert_eq!(get(target, id, handle, &mut out), 2);
            assert_eq!(out[0].value, 0.25);
            assert_eq!(out[0].shape, 2);
            assert_eq!(
                acacia_audio_automation_remove_points(
                    Some(&ffi_target(target, id)),
                    handle,
                    points[0].dsp_sample,
                    points[0].dsp_sample
                ),
                StatusCode::Ok
            );
            rx.recv().unwrap();
            assert_eq!(get(target, id, handle, &mut out), 1);
            assert_eq!(out[0].dsp_sample, points[1].dsp_sample);
            assert_eq!(replace(target, id, handle, &[]), StatusCode::Ok);
            rx.recv().unwrap();
            assert_eq!(count(target, id, handle), 0);
            assert_eq!(
                acacia_audio_automation_cancel(Some(&ffi_target(target, id)), handle),
                StatusCode::Ok
            );
            rx.recv().unwrap();
            assert_eq!(
                acacia_audio_automation_cancel(Some(&ffi_target(target, id)), handle),
                StatusCode::InvalidArgument
            );
            assert_eq!(count(target, id, handle), -1);
            let mut next = 0;
            assert_eq!(
                schedule(target, id, &points, Out::from(&mut next)),
                StatusCode::Ok
            );
            assert_ne!(next, handle);
            let mut rejected = 999;
            assert_eq!(
                schedule(target, id, &points, Out::from(&mut rejected)),
                StatusCode::PoolFull
            );
            assert_eq!(rejected, 999);
            assert_eq!(
                acacia_audio_automation_cancel(Some(&ffi_target(target, id)), next),
                StatusCode::PoolFull
            );
            assert_eq!(count(target, id, next), 2);
            rx.recv().unwrap();
            assert_eq!(
                schedule(target, id, &points, Out::from(&mut handle)),
                StatusCode::Ok
            );
            rx.recv().unwrap();
            assert_ne!(next, handle);
            assert_eq!(
                acacia_audio_automation_cancel(Some(&ffi_target(target, id)), next),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                replace(target, id, next, &points),
                StatusCode::InvalidArgument
            );
            assert!(rx.is_empty());
        }
    })
    .expect("no world is bound");
}

#[test]
fn invalid_automation_never_queues_a_partial_update() {
    let (mut world, rx) = audio_world_with_queue_capacity(16);
    let handle = enter_world(&mut world, |_| {
        let mut handle = 123;
        for (target, owner, value, shape) in [
            (3, 0, 1.0, 0),
            (2, 999, 1.0, 0),
            (0, 999, 1.0, 0),
            (2, 0, f32::NAN, 0),
            (2, 0, 1.0, 9),
            (2, 0, -1.0, 0),
        ] {
            assert_eq!(
                schedule(
                    target,
                    owner,
                    &[point(0, value, shape)],
                    Out::from(&mut handle)
                ),
                StatusCode::InvalidArgument
            );
        }
        for length in [-1, 1, 4097] {
            // SAFETY: a null array is never read.
            let status = unsafe {
                acacia_audio_automation_schedule(
                    Some(&ffi_target(2, 0)),
                    std::ptr::null(),
                    length,
                    Out::from(&mut handle),
                )
            };
            assert_eq!(status, StatusCode::InvalidArgument);
        }
        let duplicate = [point(3, 1.0, 0); 2];
        assert_eq!(
            schedule(2, 0, &duplicate, Out::from(&mut handle)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            schedule(2, 0, &duplicate[..1], Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_id: null pointer");
        assert_eq!(handle, 123);
        assert!(rx.is_empty());
        assert_eq!(
            schedule(2, 0, &duplicate[..1], Out::from(&mut handle)),
            StatusCode::Ok
        );
        rx.recv().unwrap();
        assert_eq!(
            acacia_audio_automation_remove_points(Some(&ffi_target(2, 0)), handle, 10, 9),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_automation_add_point(Some(&ffi_target(2, 0)), handle, 4, -1.0, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_automation_cancel(Some(&ffi_target(0, 0)), handle),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_automation_cancel(None, handle),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "target: null pointer");
        assert!(rx.is_empty());
        handle
    })
    .expect("no world is bound");
    assert_eq!(
        acacia_audio_automation_add_point(Some(&ffi_target(2, 0)), handle, 1, 0.5, 0),
        StatusCode::InternalError
    );
    assert_eq!(count(0, 1, handle), -1);
}

#[test]
fn automation_handles_do_not_survive_recreated_runtime_resources() {
    let points = [point(0, 0.5, 0)];
    let (mut world, rx) = audio_world_with_queue_capacity(1);
    let old = enter_world(&mut world, |_| {
        let mut old = 0;
        assert_eq!(schedule(2, 0, &points, Out::from(&mut old)), StatusCode::Ok);
        rx.recv().unwrap();
        old
    })
    .expect("no world is bound");
    drop(world);
    let (mut world, rx) = audio_world_with_queue_capacity(1);
    enter_world(&mut world, |_| {
        let mut current = 0;
        assert_eq!(
            schedule(2, 0, &points, Out::from(&mut current)),
            StatusCode::Ok
        );
        rx.recv().unwrap();
        assert_ne!(old, current);
        assert_eq!(
            acacia_audio_automation_cancel(Some(&ffi_target(2, 0)), old),
            StatusCode::InvalidArgument
        );
        assert_eq!(count(2, 0, old), -1);
        assert_eq!(count(2, 0, current), 1);
        assert!(rx.is_empty());
    })
    .expect("no world is bound");
}
