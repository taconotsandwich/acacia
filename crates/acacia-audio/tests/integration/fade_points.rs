use acacia_audio::AudioCommand;
use acacia_audio::ffi::*;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiAudioAutomationPoint, StatusCode};

use super::support::{audio_world_with_queue_capacity, make_audio_handle, play};

/// Replace a target's curve with `points`.
fn set(target: u8, id: u32, points: &[FfiAudioAutomationPoint]) -> StatusCode {
    // SAFETY: `points` holds `points.len()` readable elements.
    unsafe { acacia_audio_set_fade_points(target, id, points.as_ptr(), points.len() as i32) }
}

/// Copy a target's curve into `out` when it fits; the point count or -1.
fn get(target: u8, id: u32, out: &mut [FfiAudioAutomationPoint]) -> i32 {
    // SAFETY: `out` holds `out.len()` writable elements.
    unsafe { acacia_audio_get_fade_points(target, id, out.as_mut_ptr(), out.len() as i32) }
}

/// A target's point count, queried with a null buffer, or -1.
fn count(target: u8, id: u32) -> i32 {
    // SAFETY: a null buffer is never written.
    unsafe { acacia_audio_get_fade_points(target, id, std::ptr::null_mut(), 0) }
}

#[test]
fn fade_points_cross_ffi_and_queue_rejection_preserves_the_curve() {
    let (mut world, rx) = audio_world_with_queue_capacity(1);
    enter_world(&mut world, |_| {
        let voice = play(make_audio_handle(), None).expect("the voice plays");
        rx.recv().unwrap();
        for (target, id) in [(0, voice), (1, 0)] {
            let points = [
                FfiAudioAutomationPoint {
                    dsp_sample: 1 << 40,
                    value: 0.5,
                    shape: 0,
                },
                FfiAudioAutomationPoint {
                    dsp_sample: (1 << 40) + 32,
                    value: 1.0,
                    shape: 3,
                },
            ];
            assert_eq!(set(target, id, &points), StatusCode::Ok);
            assert_eq!(
                acacia_audio_add_fade_point(target, id, (1 << 40) + 16, 0.2, 1),
                StatusCode::PoolFull
            );
            let command = rx.recv().unwrap();
            let curve = match command {
                AudioCommand::SetVoiceFadePoints { curve, .. }
                | AudioCommand::SetBusFadePoints { curve, .. } => curve,
                command => panic!("unexpected {command:?}"),
            };
            assert_eq!(curve.value_at((1 << 40) + 16).unwrap(), 0.75);
            let mut out = [FfiAudioAutomationPoint {
                dsp_sample: 0,
                value: 0.0,
                shape: 0,
            }; 3];
            assert_eq!(get(target, id, &mut out[..1]), 2);
            assert_eq!(out[0].dsp_sample, 0);
            assert_eq!(get(target, id, &mut out), 2);
            assert_eq!(out[1].dsp_sample, points[1].dsp_sample);
            assert_eq!(out[1].shape, 3);
            assert_eq!(
                acacia_audio_add_fade_point(target, id, points[0].dsp_sample, 0.25, 2),
                StatusCode::Ok
            );
            rx.recv().unwrap();
            assert_eq!(get(target, id, &mut out), 2);
            assert_eq!(out[0].value, 0.25);
            assert_eq!(out[0].shape, 2);
            assert_eq!(
                acacia_audio_remove_fade_points(
                    target,
                    id,
                    points[0].dsp_sample,
                    points[0].dsp_sample
                ),
                StatusCode::Ok
            );
            rx.recv().unwrap();
            assert_eq!(get(target, id, &mut out), 1);
            assert_eq!(out[0].dsp_sample, points[1].dsp_sample);
            // SAFETY: a null array with a zero count is never read.
            let cleared = unsafe { acacia_audio_set_fade_points(target, id, std::ptr::null(), 0) };
            assert_eq!(cleared, StatusCode::Ok);
            rx.recv().unwrap();
            assert_eq!(count(target, id), 0);
        }
    })
    .expect("no world is bound");
}

#[test]
fn invalid_fade_curve_never_queues_a_partial_update() {
    let (mut world, rx) = audio_world_with_queue_capacity(16);
    enter_world(&mut world, |_| {
        for (target, id, sample, volume, shape) in [
            (2, 0, 0, 1.0, 0),
            (1, 999, 0, 1.0, 0),
            (0, 999, 0, 1.0, 0),
            (1, 0, 0, f32::NAN, 0),
            (1, 0, 0, 1.0, 9),
            (1, 0, 0, -1.0, 0),
        ] {
            assert_eq!(
                acacia_audio_add_fade_point(target, id, sample, volume, shape),
                StatusCode::InvalidArgument
            );
        }
        assert_eq!(
            acacia_audio_remove_fade_points(1, 0, 10, 9),
            StatusCode::InvalidArgument
        );
        for length in [-1, 1, 4097] {
            // SAFETY: a null array is never read.
            let status = unsafe { acacia_audio_set_fade_points(1, 0, std::ptr::null(), length) };
            assert_eq!(status, StatusCode::InvalidArgument);
        }
        let duplicate = [FfiAudioAutomationPoint {
            dsp_sample: 3,
            value: 1.0,
            shape: 0,
        }; 2];
        assert_eq!(set(1, 0, &duplicate), StatusCode::InvalidArgument);
        assert!(rx.is_empty());
    })
    .expect("no world is bound");
    assert_eq!(
        acacia_audio_add_fade_point(1, 0, 1, 0.5, 0),
        StatusCode::InternalError
    );
    assert_eq!(count(0, 1), -1);
}
