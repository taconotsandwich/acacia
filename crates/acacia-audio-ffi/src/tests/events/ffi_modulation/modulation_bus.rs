use super::*;
use crate::events::modulator_control::acacia_audio_bus_get_modulator;
use crate::events::modulator_control::acacia_audio_bus_set_modulator;
use acacia_audio_core::BusId;
use acacia_audio_device::AudioMixer;
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_voice::{voice::modulation::ModulatorAction, voice::modulation::ModulatorOwner};

/// Install `input` in `slot` of `bus`, returning the status and the handle
/// written.
fn set_bus(
    bus: u32,
    slot: u32,
    input: Option<&FfiAudioModulator>,
) -> (StatusCode, FfiAudioModulatorHandle) {
    kept(no_handle(), |out| {
        acacia_audio_bus_set_modulator(bus, slot, input, out)
    })
}

/// The installation handle in `slot` of `bus`.
fn bus_handle(bus: u32, slot: u32) -> Result<FfiAudioModulatorHandle, StatusCode> {
    match kept(no_handle(), |out| {
        acacia_audio_bus_get_modulator(bus, slot, out)
    }) {
        (StatusCode::Ok, handle) => Ok(handle),
        (status, _) => Err(status),
    }
}

#[test]
fn bus_modulation_ffi_handles_dispatch_controls_and_reject_stale_owners() {
    let (mut world, receiver) = super::super::support::mixer_world();
    let input = FfiAudioModulator {
        attack: 0.02,
        sustain: 0.5,
        release: 0.1,
        ..modulator(2)
    };
    enter_world(&mut world, |scope| {
        assert_eq!(bus_handle(0, 3).map(|current| current.id), Ok(0));
        let (status, first) = set_bus(0, 3, Some(&input));
        assert_eq!(status, StatusCode::Ok);
        assert_eq!((first.kind, first.owner, first.slot), (2, 0, 3));
        assert!(matches!(
            receiver.recv().unwrap(),
            AudioCommand::SetBusModulator {
                bus: BusId(0),
                slot: 3,
                modulator: Some(_)
            }
        ));
        let out = definition(first).unwrap();
        assert_eq!(
            (out.kind, out.attack, out.sustain, out.release),
            (2, 0.02, 0.5, 0.1)
        );
        let owner = scope.with_mut(|world| {
            world
                .resource::<AudioMixer>()
                .modulator_handle(BusId(0), 3)
                .unwrap()
                .unwrap()
                .owner
        });
        assert_eq!(owner, ModulatorOwner::Bus(BusId(0)));
        assert_eq!(acacia_audio_modulator_release(Some(&first)), StatusCode::Ok);
        assert!(matches!(
            receiver.recv().unwrap(),
            AudioCommand::ControlBusModulator {
                bus: BusId(0),
                slot: 3,
                action: ModulatorAction::Release
            }
        ));
        assert_eq!(acacia_audio_modulator_restart(Some(&first)), StatusCode::Ok);
        assert!(matches!(
            receiver.recv().unwrap(),
            AudioCommand::ControlBusModulator {
                bus: BusId(0),
                slot: 3,
                action: ModulatorAction::Restart { release: false }
            }
        ));
        let (status, current) = set_bus(0, 3, Some(&input));
        assert_eq!(status, StatusCode::Ok);
        receiver.recv().unwrap();
        assert_ne!(first.id, current.id);
        for invalid in [
            first,
            FfiAudioModulatorHandle { kind: 0, ..current },
            FfiAudioModulatorHandle {
                owner: 999,
                ..current
            },
            FfiAudioModulatorHandle { slot: 4, ..current },
        ] {
            let (status, out) = kept(modulator(255), |out| {
                acacia_audio_modulator_get(Some(&invalid), out)
            });
            assert_eq!(status, StatusCode::InvalidArgument);
            assert_eq!(out.kind, 255);
            assert_eq!(
                acacia_audio_modulator_remove(Some(&invalid)),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_audio_modulator_restart(Some(&invalid)),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_audio_modulator_release(Some(&invalid)),
                StatusCode::InvalidArgument
            );
            assert!(receiver.is_empty());
        }
        assert_eq!(
            acacia_audio_modulator_remove(Some(&current)),
            StatusCode::Ok
        );
        assert!(matches!(
            receiver.recv().unwrap(),
            AudioCommand::SetBusModulator {
                modulator: None,
                ..
            }
        ));
        assert_eq!(definition(current).err(), Some(StatusCode::InvalidArgument));
        assert_eq!(bus_handle(0, 3).map(|current| current.id), Ok(0));
    })
    .expect("no world is bound");
}

#[test]
fn bus_modulation_ffi_rejects_invalid_targets_and_preserves_slot_on_queue_failure() {
    let (mut world, receiver) = super::super::support::audio_world_with_queue_capacity(1);
    let input = FfiAudioModulator {
        min: 0.5,
        max: 0.5,
        ..modulator(3)
    };
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_audio_bus_set_modulator(0, 0, Some(&input), Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out: null pointer");
        assert!(receiver.is_empty());
        for target in [1, 4, 5] {
            let invalid = FfiAudioModulator { target, ..input };
            let (status, rejected) = set_bus(0, 0, Some(&invalid));
            assert_eq!(status, StatusCode::InvalidArgument);
            assert_eq!(rejected.id, 0);
        }
        for (bus, slot) in [(999, 0), (0, 8)] {
            assert_eq!(
                set_bus(bus, slot, Some(&input)).0,
                StatusCode::InvalidArgument
            );
        }
        assert!(receiver.is_empty());
        let (status, first) = set_bus(0, 0, Some(&input));
        assert_eq!(status, StatusCode::Ok);
        let (status, replacement) =
            kept(first, |out| acacia_audio_bus_set_modulator(0, 0, None, out));
        assert_ne!(status, StatusCode::Ok);
        assert_eq!(replacement.id, first.id);
        assert_ne!(acacia_audio_modulator_restart(Some(&first)), StatusCode::Ok);
        let out = definition(first).unwrap();
        assert_eq!((out.kind, out.min), (3, 0.5));
        receiver.recv().unwrap();
        assert_eq!(
            acacia_audio_modulator_release(Some(&first)),
            StatusCode::InvalidArgument
        );
        assert!(receiver.is_empty());
        assert_eq!(
            acacia_audio_bus_get_modulator(0, 0, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out: null pointer");
        let (status, replacement) =
            kept(first, |out| acacia_audio_bus_set_modulator(0, 0, None, out));
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(replacement.id, 0);
        receiver.recv().unwrap();
    })
    .expect("no world is bound");
    assert_eq!(bus_handle(0, 0).err(), Some(StatusCode::InternalError));
}
