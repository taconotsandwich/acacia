use super::support::{audio_world_with_queue_capacity, kept, make_audio_handle, play};
use acacia_audio::{AudioCommand, ClockAutomationTarget, DspEffectKind, EffectTarget};
use acacia_audio_ffi::ffi_types::{
    FfiAudioAutomationPoint, FfiAudioAutomationTarget, FfiAudioEffectHandle,
};
use acacia_audio_ffi::*;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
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

/// Add a gain effect to a voice (kind 5) or bus (kind 6).
fn add_effect(kind: u8, owner: u32) -> FfiAudioEffectHandle {
    let blank = FfiAudioEffectHandle {
        generation: 0,
        target_id: 0,
        slot: 0,
        target_kind: 0,
    };
    let (status, effect) = kept(blank, |out| {
        if kind == 5 {
            acacia_audio_voice_add_effect(owner, DspEffectKind::Gain as u8, out)
        } else {
            acacia_audio_bus_add_effect(owner, DspEffectKind::Gain as u8, out)
        }
    });
    assert_eq!(status, StatusCode::Ok);
    effect
}

#[test]
fn effect_curves_cross_ffi_with_generation_checks_and_atomic_queue_failure() {
    let (mut world, rx) = audio_world_with_queue_capacity(1);
    enter_world(&mut world, |_| {
        let voice = play(make_audio_handle(), None).expect("the voice plays");
        rx.recv().unwrap();
        for (kind, owner) in [(5, voice), (6, 0)] {
            let effect = add_effect(kind, owner);
            rx.recv().unwrap();
            let target = FfiAudioAutomationTarget {
                generation: effect.generation,
                owner,
                destination: 0,
                slot: effect.slot,
                index: 0,
                kind,
                tap: 0,
            };
            let point = FfiAudioAutomationPoint {
                dsp_sample: 1 << 42,
                value: -12.0,
                shape: 0,
            };
            let mut id = 0;
            assert_eq!(
                schedule(&target, &[point], Out::from(&mut id)),
                StatusCode::Ok
            );
            assert_ne!(id, 0);
            assert_eq!(
                acacia_audio_automation_cancel(Some(&target), id),
                StatusCode::PoolFull
            );
            let AudioCommand::SetAutomation {
                target: resolved,
                curve,
                ..
            } = rx.recv().unwrap()
            else {
                panic!("expected effect automation command")
            };
            let ClockAutomationTarget::EffectParameter {
                effect: resolved,
                index,
            } = resolved
            else {
                panic!("expected effect parameter target")
            };
            assert_eq!(resolved.generation, effect.generation);
            assert_eq!(resolved.slot, effect.slot as usize);
            assert_eq!(index, 0);
            assert_eq!(matches!(resolved.target, EffectTarget::Voice(_)), kind == 5);
            assert_eq!(curve.value_at(point.dsp_sample), Some(-12.0));
            let blank = FfiAudioAutomationPoint {
                dsp_sample: 0,
                value: 0.0,
                shape: 0,
            };
            let mut output = [blank; 2];
            assert_eq!(get(&target, id, &mut output), 1);
            assert_eq!(output[0].dsp_sample, point.dsp_sample);
            assert_eq!(output[0].value, -12.0);
            for invalid in [
                FfiAudioAutomationTarget {
                    generation: effect.generation ^ (1 << 48),
                    ..target
                },
                FfiAudioAutomationTarget {
                    owner: u32::MAX,
                    ..target
                },
                FfiAudioAutomationTarget { slot: 7, ..target },
                FfiAudioAutomationTarget { index: 1, ..target },
            ] {
                assert_eq!(
                    acacia_audio_automation_cancel(Some(&invalid), id),
                    StatusCode::InvalidArgument
                );
                assert_eq!(get(&invalid, id, &mut output), -1);
            }
            assert_eq!(
                acacia_audio_automation_add_point(
                    Some(&target),
                    id,
                    point.dsp_sample + 16,
                    -6.0,
                    3
                ),
                StatusCode::Ok
            );
            rx.recv().unwrap();
            assert_eq!(get(&target, id, &mut output[..1]), 2);
            assert_eq!(output[1].dsp_sample, 0);
            assert_eq!(
                acacia_audio_automation_remove_points(
                    Some(&target),
                    id,
                    point.dsp_sample,
                    point.dsp_sample,
                ),
                StatusCode::Ok
            );
            rx.recv().unwrap();
            assert_eq!(get(&target, id, &mut output), 1);
            assert_eq!(output[0].value, -6.0);
            assert_eq!(output[0].shape, 3);
            // SAFETY: `point` is one readable element.
            let replaced = unsafe { acacia_audio_automation_replace(Some(&target), id, &point, 1) };
            assert_eq!(replaced, StatusCode::Ok);
            rx.recv().unwrap();
            assert_eq!(
                acacia_audio_automation_add_point(Some(&target), id, point.dsp_sample, 100.0, 0),
                StatusCode::InvalidArgument
            );
            assert!(rx.is_empty());
            assert_eq!(
                acacia_audio_automation_cancel(Some(&target), id),
                StatusCode::Ok
            );
            rx.recv().unwrap();
            assert_eq!(
                schedule(&target, &[point], Out::from(&mut id)),
                StatusCode::Ok
            );
            rx.recv().unwrap();
            assert_eq!(acacia_audio_effect_remove(effect), StatusCode::Ok);
            rx.recv().unwrap();
            let replacement = add_effect(kind, owner);
            rx.recv().unwrap();
            assert_ne!(replacement.generation, target.generation);
            assert_eq!(
                acacia_audio_automation_cancel(Some(&target), id),
                StatusCode::InvalidArgument
            );
            let old_id = id;
            assert_eq!(
                schedule(&target, &[point], Out::from(&mut id)),
                StatusCode::InvalidArgument
            );
            assert_eq!(id, old_id);
            assert_eq!(acacia_audio_effect_remove(replacement), StatusCode::Ok);
            rx.recv().unwrap();
        }
    })
    .expect("no world is bound");
}

#[test]
fn malformed_effect_automation_targets_fail_without_a_world() {
    let target = FfiAudioAutomationTarget {
        generation: 1,
        owner: 0,
        destination: 0,
        slot: 0,
        index: 0,
        kind: 5,
        tap: 0,
    };
    for invalid in [
        FfiAudioAutomationTarget {
            generation: 0,
            ..target
        },
        FfiAudioAutomationTarget { slot: 8, ..target },
        FfiAudioAutomationTarget {
            index: 64,
            ..target
        },
        FfiAudioAutomationTarget {
            destination: 1,
            ..target
        },
        FfiAudioAutomationTarget { tap: 1, ..target },
        FfiAudioAutomationTarget { kind: 8, ..target },
        FfiAudioAutomationTarget { kind: 0, ..target },
    ] {
        let mut id = 789;
        assert_eq!(
            schedule(&invalid, &[], Out::from(&mut id)),
            StatusCode::InvalidArgument
        );
        assert_eq!(id, 789);
    }
}
