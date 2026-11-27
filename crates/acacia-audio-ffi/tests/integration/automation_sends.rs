use acacia_audio::*;
use acacia_audio_ffi::ffi_types::{FfiAudioAutomationPoint, FfiAudioAutomationTarget};
use acacia_audio_ffi::*;
use acacia_ecs::world::World;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::ffi::world_ptr::enter_world;

/// Schedule one point on `target`, writing the new handle to `out_id`.
fn schedule(
    target: Option<&FfiAudioAutomationTarget>,
    point: &FfiAudioAutomationPoint,
    out_id: Out<'_, u64>,
) -> StatusCode {
    // SAFETY: `point` is one readable element.
    unsafe { acacia_audio_automation_schedule(target, point, 1, out_id) }
}

/// Copy a handle's points into `out` when they fit; the point count or -1.
fn get(
    target: Option<&FfiAudioAutomationTarget>,
    id: u64,
    out: &mut FfiAudioAutomationPoint,
) -> i32 {
    // SAFETY: `out` is one writable element.
    unsafe { acacia_audio_automation_get_points(target, id, out, 1) }
}

fn empty_point() -> FfiAudioAutomationPoint {
    FfiAudioAutomationPoint {
        dsp_sample: 0,
        value: 0.0,
        shape: 0,
    }
}

#[test]
fn send_automation_targets_round_trip_and_route_removal_invalidates_handles() {
    let config = AudioConfig {
        buses: vec![
            BusConfig {
                name: "Dry".into(),
                id: Some(11),
                ..Default::default()
            },
            BusConfig {
                name: "Wet".into(),
                id: Some(29),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(8);
    let mut state = AudioState::new(tx, &config);
    let voice = state
        .play(
            &AudioClip::buffered(
                std::sync::Arc::from([0.25; 4]),
                48_000,
                1,
                4,
                4.0 / 48_000.0,
            ),
            &PlayOptions::default(),
        )
        .unwrap();
    rx.recv().unwrap();
    let mixer = AudioMixer::new(state.mixer_parts(), &config).unwrap();
    let mut world = World::new();
    world.insert_resource(state);
    world.insert_resource(mixer);
    enter_world(&mut world, |_| {
        for (kind, owner) in [(3, voice.0), (4, 11)] {
            for tap in [0, 1] {
                let target = FfiAudioAutomationTarget {
                    generation: 0,
                    owner,
                    destination: 29,
                    slot: 0,
                    index: 0,
                    kind,
                    tap,
                };
                let set_send = if kind == 3 {
                    acacia_audio_voice_set_send
                } else {
                    acacia_audio_bus_set_send
                };
                let get_send = if kind == 3 {
                    acacia_audio_voice_get_send
                } else {
                    acacia_audio_bus_get_send
                };
                let point = FfiAudioAutomationPoint {
                    dsp_sample: 1 << 42,
                    value: 0.25,
                    shape: 0,
                };
                let mut handle = 999;
                assert_eq!(
                    schedule(Some(&target), &point, Out::from(&mut handle)),
                    StatusCode::InvalidArgument
                );
                assert_eq!(handle, 999);
                assert_eq!(set_send(owner, 29, 0.5, tap), StatusCode::Ok);
                rx.recv().unwrap();
                assert_eq!(
                    schedule(Some(&target), &point, Out::from(&mut handle)),
                    StatusCode::Ok
                );
                match rx.recv().unwrap() {
                    AudioCommand::SetAutomation { target, curve, .. } => {
                        let tap = if tap == 0 {
                            SendTap::PostFader
                        } else {
                            SendTap::PreFader
                        };
                        let expected = if kind == 3 {
                            ClockAutomationTarget::VoiceSend {
                                voice,
                                bus: BusId(29),
                                tap,
                            }
                        } else {
                            ClockAutomationTarget::BusSend {
                                source: BusId(11),
                                destination: BusId(29),
                                tap,
                            }
                        };
                        assert_eq!(target, expected);
                        assert_eq!(curve.value_at(1 << 42), Some(0.25));
                    }
                    command => panic!("unexpected command {command:?}"),
                }
                assert_eq!(get_send(owner, 29, tap), 0.5);
                let mut out = empty_point();
                assert_eq!(get(Some(&target), handle, &mut out), 1);
                assert_eq!(out.dsp_sample, point.dsp_sample);
                assert_eq!(out.value, 0.25);
                let wrong_tap = FfiAudioAutomationTarget {
                    tap: 1 - tap,
                    ..target
                };
                assert_eq!(
                    acacia_audio_automation_cancel(Some(&wrong_tap), handle),
                    StatusCode::InvalidArgument
                );
                assert_eq!(set_send(owner, 29, 0.0, tap), StatusCode::Ok);
                rx.recv().unwrap();
                assert_eq!(set_send(owner, 29, 0.5, tap), StatusCode::Ok);
                rx.recv().unwrap();
                assert_eq!(
                    acacia_audio_automation_cancel(Some(&target), handle),
                    StatusCode::InvalidArgument
                );
                assert_eq!(get(Some(&target), handle, &mut out), -1);
                assert!(rx.is_empty());
                assert_eq!(set_send(owner, 29, 0.0, tap), StatusCode::Ok);
                rx.recv().unwrap();
            }
        }
    })
    .expect("no world is bound");
}

#[test]
fn automation_target_validation_precedes_world_access() {
    let mut out = 987;
    let point = FfiAudioAutomationPoint {
        dsp_sample: 0,
        value: 1.0,
        shape: 0,
    };
    for target in [
        FfiAudioAutomationTarget {
            generation: 0,
            owner: 0,
            destination: 0,
            slot: 0,
            index: 0,
            kind: 5,
            tap: 0,
        },
        FfiAudioAutomationTarget {
            generation: 0,
            owner: 0,
            destination: 0,
            slot: 0,
            index: 0,
            kind: 3,
            tap: 2,
        },
        FfiAudioAutomationTarget {
            generation: 0,
            owner: 0,
            destination: 29,
            slot: 0,
            index: 0,
            kind: 2,
            tap: 0,
        },
    ] {
        assert_eq!(
            schedule(Some(&target), &point, Out::from(&mut out)),
            StatusCode::InvalidArgument
        );
        assert_eq!(out, 987);
    }
    assert_eq!(
        schedule(None, &point, Out::from(&mut out)),
        StatusCode::InvalidArgument
    );
    // SAFETY: a null buffer is never written.
    let count = unsafe { acacia_audio_automation_get_points(None, 1, std::ptr::null_mut(), 0) };
    assert_eq!(count, -1);
    assert_eq!(
        acacia_audio_automation_cancel(None, 1),
        StatusCode::InvalidArgument
    );
}
