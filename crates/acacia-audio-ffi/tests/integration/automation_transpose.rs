use super::support::{audio_world_with_queue_capacity, make_audio_handle, play};
use acacia_audio::{AudioCommand, ClockAutomationTarget, VoiceId};
use acacia_audio_ffi::ffi_types::{FfiAudioAutomationPoint, FfiAudioAutomationTarget};
use acacia_audio_ffi::*;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::assets::release_asset_handle;
use acacia_scripting_core::ffi::world_ptr::enter_world;

/// Schedule `points` on `target`, writing the new handle to `out_id`.
fn schedule(
    target: &FfiAudioAutomationTarget,
    points: &[FfiAudioAutomationPoint],
    out_id: Out<'_, u64>,
) -> StatusCode {
    // SAFETY: `points` holds `points.len()` readable elements.
    unsafe {
        acacia_audio_automation_schedule(Some(target), points.as_ptr(), points.len() as i32, out_id)
    }
}

/// Copy a handle's points into `out` when they fit; the point count or -1.
fn get(target: &FfiAudioAutomationTarget, id: u64, out: &mut [FfiAudioAutomationPoint]) -> i32 {
    // SAFETY: `out` holds `out.len()` writable elements.
    unsafe {
        acacia_audio_automation_get_points(Some(target), id, out.as_mut_ptr(), out.len() as i32)
    }
}

fn transposition(owner: u32) -> FfiAudioAutomationTarget {
    FfiAudioAutomationTarget {
        generation: 0,
        owner,
        destination: 0,
        slot: 0,
        index: 0,
        kind: 7,
        tap: 0,
    }
}

#[test]
fn transposition_curves_cross_ffi_and_keep_the_base_independent() {
    let (mut world, rx) = audio_world_with_queue_capacity(1);
    enter_world(&mut world, |_| {
        let clip = make_audio_handle();
        let voice = play(clip, None).expect("the voice plays");
        release_asset_handle(clip).unwrap();
        rx.recv().unwrap();
        let target = transposition(voice);
        let points = [
            FfiAudioAutomationPoint {
                dsp_sample: 1 << 42,
                value: -12.0,
                shape: 0,
            },
            FfiAudioAutomationPoint {
                dsp_sample: (1 << 42) + 128,
                value: 12.0,
                shape: 0,
            },
        ];
        let mut id = 0;
        assert_eq!(
            schedule(&target, &points, Out::from(&mut id)),
            StatusCode::Ok
        );
        let mut lookahead = 0;
        assert_eq!(
            acacia_audio_voice_get_time_stretch_lookahead(voice, Out::from(&mut lookahead)),
            StatusCode::Ok
        );
        assert!(lookahead > 0);
        assert_eq!(
            acacia_audio_automation_cancel(Some(&target), id),
            StatusCode::PoolFull
        );
        let AudioCommand::SetAutomation {
            target: resolved,
            curve,
            prepared,
        } = rx.recv().unwrap()
        else {
            panic!("expected transposition preparation with its curve")
        };
        assert_eq!(
            resolved,
            ClockAutomationTarget::VoiceTransposition(VoiceId(voice))
        );
        assert!(prepared.is_some());
        assert_eq!(curve.value_at((1 << 42) + 64), Some(0.0));
        let blank = FfiAudioAutomationPoint {
            dsp_sample: 0,
            value: 0.0,
            shape: 0,
        };
        let mut output = [blank; 2];
        assert_eq!(get(&target, id, &mut output), 2);
        assert_eq!(output[0].dsp_sample, points[0].dsp_sample);
        assert_eq!(output[1].value, 12.0);
        assert_eq!(
            acacia_audio_voice_set_transpose_semitones(voice, -7.0),
            StatusCode::Ok
        );
        let AudioCommand::SetVoiceTimeStretch {
            options, prepared, ..
        } = rx.recv().unwrap()
        else {
            panic!("expected a base transposition edit")
        };
        assert!(prepared.is_none());
        assert_eq!(options.transpose_semitones, -7.0);
        let (mut tempo, mut transpose, mut quality) = (0.0_f32, 0.0_f32, 0_u8);
        assert_eq!(
            acacia_audio_voice_get_time_stretch(
                voice,
                Out::from(&mut tempo),
                Out::from(&mut transpose),
                Out::from(&mut quality),
            ),
            StatusCode::Ok
        );
        assert_eq!((tempo, transpose), (1.0, -7.0));
        assert_eq!(
            acacia_audio_automation_add_point(Some(&target), id, (1 << 42) + 64, 6.0, 0),
            StatusCode::Ok
        );
        rx.recv().unwrap();
        assert_eq!(
            acacia_audio_automation_remove_points(
                Some(&target),
                id,
                (1 << 42) + 64,
                (1 << 42) + 64
            ),
            StatusCode::Ok
        );
        rx.recv().unwrap();
        // SAFETY: `points` holds at least one readable element.
        let replaced =
            unsafe { acacia_audio_automation_replace(Some(&target), id, points.as_ptr(), 1) };
        assert_eq!(replaced, StatusCode::Ok);
        rx.recv().unwrap();
        for value in [-24.1, 24.1, f32::NAN] {
            assert_eq!(
                acacia_audio_automation_add_point(Some(&target), id, 0, value, 0),
                StatusCode::InvalidArgument
            );
        }
        assert!(rx.is_empty());
        assert_eq!(
            acacia_audio_automation_cancel(Some(&target), id),
            StatusCode::Ok
        );
        let AudioCommand::SetAutomation {
            curve, prepared, ..
        } = rx.recv().unwrap()
        else {
            panic!("expected cancellation")
        };
        assert!(prepared.is_none());
        assert!(curve.points().is_empty());
        assert_eq!(get(&target, id, &mut output), -1);
        assert_eq!(
            acacia_audio_automation_cancel(Some(&target), id),
            StatusCode::InvalidArgument
        );
        let invalid_voice = FfiAudioAutomationTarget {
            owner: u32::MAX,
            ..target
        };
        let previous_id = id;
        assert_eq!(
            schedule(&invalid_voice, &points, Out::from(&mut id)),
            StatusCode::InvalidArgument
        );
        assert_eq!(id, previous_id);
    })
    .expect("no world is bound");
}

#[test]
fn transposition_rejects_unrelated_target_fields_before_world_access() {
    let target = transposition(42);
    for invalid in [
        FfiAudioAutomationTarget {
            generation: 1,
            ..target
        },
        FfiAudioAutomationTarget { slot: 1, ..target },
        FfiAudioAutomationTarget { index: 1, ..target },
        FfiAudioAutomationTarget {
            destination: 1,
            ..target
        },
        FfiAudioAutomationTarget { tap: 1, ..target },
    ] {
        let mut id = 987;
        assert_eq!(
            schedule(&invalid, &[], Out::from(&mut id)),
            StatusCode::InvalidArgument
        );
        assert_eq!(id, 987);
    }
}
