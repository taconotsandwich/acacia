use acacia_audio_core::engine::RawId as _;
use std::sync::Arc;

use crate::device::modulation::acacia_audio_get_modulation_latency_frames;
use crate::device::preset::acacia_audio_voice_apply_preset;
use crate::events::modulator_control::acacia_audio_modulator_get;
use crate::events::modulator_control::acacia_audio_modulator_release;
use crate::events::modulator_control::acacia_audio_modulator_restart;
use crate::events::modulator_control::acacia_audio_voice_get_modulator;
use crate::ffi_types::{FfiAudioModulator, FfiAudioModulatorHandle, FfiAudioPreset};
use acacia_audio_core::clip::AudioClip;
use acacia_audio_device::{Audio, AudioState};
use acacia_audio_effects::effects::AudioEffectKind;
use acacia_audio_effects::effects::Limiter;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_ffi_abi::Out;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::support::kept;

/// A volume modulator of `kind` with every other field zero.
fn modulator(kind: u8) -> FfiAudioModulator {
    FfiAudioModulator {
        seed: 0,
        kind,
        waveform: 0,
        target: 0,
        target_pre_fader: 0,
        target_slot: 0,
        target_effect: 0,
        target_parameter: 0,
        amount: 0.0,
        source_bus: 0,
        source_inverted: 0,
        combination: 0,
        floor_db: 0.0,
        ceiling_db: 0.0,
        target_bus: 0,
        min: 0.0,
        max: 0.0,
        rate_hz: 0.0,
        phase: 0.0,
        attack: 0.0,
        hold: 0.0,
        decay: 0.0,
        sustain: 0.0,
        release: 0.0,
    }
}

/// The handle of an empty slot.
fn no_handle() -> FfiAudioModulatorHandle {
    FfiAudioModulatorHandle {
        id: 0,
        owner: 0,
        kind: 0,
        slot: 0,
    }
}

/// Install `input` in slot 0 of `voice` through a voice preset, returning the
/// status and the resulting handle when installation succeeded.
fn set(voice: u32, input: Option<&FfiAudioModulator>) -> (StatusCode, FfiAudioModulatorHandle) {
    let preset = FfiAudioPreset {
        effects: std::ptr::null(),
        sends: std::ptr::null(),
        effect_count: 0,
        send_count: 0,
        modulators: input.map_or(std::ptr::null(), std::ptr::from_ref),
        modulator_count: u32::from(input.is_some()),
    };
    // SAFETY: `input` is valid for 1 element when `modulator_count == 1`.
    let status = unsafe { acacia_audio_voice_apply_preset(voice, Some(&preset)) };
    if status != StatusCode::Ok {
        return (status, no_handle());
    }
    (status, handle(voice).unwrap_or_else(|_| no_handle()))
}

/// The installation handle in slot 0 of `voice`.
fn handle(voice: u32) -> Result<FfiAudioModulatorHandle, StatusCode> {
    match kept(no_handle(), |out| acacia_audio_voice_get_modulator(voice, 0, out)) {
        (StatusCode::Ok, handle) => Ok(handle),
        (status, _) => Err(status),
    }
}

/// The definition behind `handle`.
fn definition(handle: FfiAudioModulatorHandle) -> Result<FfiAudioModulator, StatusCode> {
    match kept(modulator(0), |out| acacia_audio_modulator_get(Some(&handle), out)) {
        (StatusCode::Ok, out) => Ok(out),
        (status, _) => Err(status),
    }
}

/// The definition installed in slot 0 of `voice`.
fn read(voice: u32) -> Result<FfiAudioModulator, StatusCode> {
    definition(handle(voice)?)
}

#[path = "modulation_retrigger.rs"]
mod retrigger;

#[path = "modulation_bus.rs"]
mod bus;

#[path = "modulation_lifetime.rs"]
mod lifetime;

#[path = "modulation_custom.rs"]
mod custom;

#[test]
fn modulator_ffi_copies_all_kinds_and_rejects_invalid_edits() {
    let (mut world, receiver) = super::support::voice_world();
    let clip = AudioClip::buffered(Arc::from([1.0; 128]), 48_000, 1, 128, 128.0 / 48_000.0);
    let voice = AudioState::of_mut(&mut world.resource_mut::<Audio>())
        .play(&clip, &AudioPlayOptions::default())
        .unwrap();
    receiver.recv().unwrap();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_get_modulation_latency_frames(), 512);
        assert_eq!(handle(voice.raw()), Ok(no_handle()));
        let mut transposition_prepared = false;
        for input in [
            FfiAudioModulator {
                target: 5,
                amount: 12.0,
                min: -1.0,
                max: 1.0,
                ..modulator(3)
            },
            FfiAudioModulator {
                target: 5,
                combination: 1,
                amount: -12.0,
                min: -0.5,
                max: 0.5,
                ..modulator(3)
            },
            FfiAudioModulator {
                target: 5,
                combination: 2,
                amount: 24.0,
                min: -1.0,
                max: 1.0,
                ..modulator(3)
            },
            FfiAudioModulator {
                target: 4,
                min: -1.0,
                max: 1.0,
                ..modulator(3)
            },
            FfiAudioModulator {
                target: 4,
                combination: 1,
                min: -0.5,
                max: 0.5,
                ..modulator(3)
            },
            FfiAudioModulator {
                target: 4,
                combination: 2,
                min: -1.0,
                max: 1.0,
                ..modulator(3)
            },
            FfiAudioModulator {
                min: -1.0,
                max: 1.0,
                combination: 1,
                ..modulator(3)
            },
            FfiAudioModulator {
                min: 0.5,
                max: 0.5,
                combination: 2,
                ..modulator(3)
            },
            FfiAudioModulator {
                source_bus: 42,
                source_inverted: 1,
                floor_db: -50.0,
                ceiling_db: 6.0,
                attack: 0.01,
                release: 0.2,
                min: 0.1,
                max: 0.9,
                ..modulator(4)
            },
            FfiAudioModulator {
                target: 3,
                combination: 1,
                target_slot: 7,
                target_effect: AudioEffectKind::Gain as u8,
                target_parameter: 0,
                amount: -12.0,
                rate_hz: 2.0,
                min: -1.0,
                max: 1.0,
                ..modulator(1)
            },
            FfiAudioModulator {
                target: 2,
                target_bus: 42,
                target_pre_fader: 1,
                min: 0.5,
                max: 1.0,
                ..modulator(3)
            },
            FfiAudioModulator {
                target: 1,
                waveform: 2,
                rate_hz: 7.0,
                phase: 0.25,
                min: 0.1,
                max: 0.9,
                ..modulator(1)
            },
            FfiAudioModulator {
                attack: 0.01,
                hold: 0.02,
                decay: 0.03,
                sustain: 0.5,
                release: 0.04,
                ..modulator(2)
            },
            FfiAudioModulator {
                seed: u64::MAX,
                min: 0.2,
                max: 0.8,
                rate_hz: 5.0,
                ..modulator(3)
            },
        ] {
            assert_eq!(set(voice.raw(), Some(&input)).0, StatusCode::Ok);
            let acacia_audio_mixer::command::AudioCommand::SetVoicePreset {
                modulators,
                time_stretch,
                ..
            } = receiver.recv().unwrap()
            else {
                panic!("expected preset");
            };
            let definition = modulators[0].expect("expected modulator");
            assert_eq!(time_stretch.is_some(), input.target == 5 && !transposition_prepared);
            transposition_prepared |= time_stretch.is_some();
            assert_eq!(definition.combination() as u8, input.combination);
            assert_eq!(read(voice.raw()), Ok(input));
        }
        for input in [
            FfiAudioModulator {
                target: 5,
                amount: f32::NAN,
                ..modulator(3)
            },
            FfiAudioModulator {
                target: 5,
                amount: f32::INFINITY,
                ..modulator(3)
            },
            FfiAudioModulator {
                combination: 3,
                ..modulator(3)
            },
            FfiAudioModulator {
                combination: 2,
                min: -1.0,
                max: 1.0,
                ..modulator(3)
            },
            FfiAudioModulator {
                source_inverted: 2,
                floor_db: -20.0,
                ..modulator(4)
            },
            FfiAudioModulator {
                floor_db: 0.0,
                ceiling_db: -20.0,
                ..modulator(4)
            },
            FfiAudioModulator {
                floor_db: -20.0,
                attack: -1.0,
                ..modulator(4)
            },
            FfiAudioModulator {
                target: 3,
                combination: 1,
                target_effect: 255,
                ..modulator(3)
            },
            FfiAudioModulator {
                target: 3,
                combination: 1,
                target_effect: AudioEffectKind::Gain as u8,
                target_parameter: 1,
                ..modulator(3)
            },
            FfiAudioModulator {
                target: 3,
                combination: 1,
                target_effect: AudioEffectKind::Gain as u8,
                target_slot: 8,
                ..modulator(3)
            },
            FfiAudioModulator {
                target: 3,
                combination: 1,
                target_effect: AudioEffectKind::Limiter as u8,
                target_parameter: Limiter::LOOKAHEAD_MS as u16,
                ..modulator(3)
            },
            FfiAudioModulator {
                min: -1.0,
                max: 1.0,
                ..modulator(3)
            },
            FfiAudioModulator {
                target: 255,
                ..modulator(3)
            },
            FfiAudioModulator {
                target: 2,
                target_pre_fader: 2,
                ..modulator(3)
            },
            modulator(255),
            FfiAudioModulator {
                waveform: 4,
                rate_hz: 1.0,
                ..modulator(1)
            },
            FfiAudioModulator {
                rate_hz: f32::NAN,
                ..modulator(1)
            },
            FfiAudioModulator {
                release: -1.0,
                ..modulator(2)
            },
            FfiAudioModulator {
                min: 2.0,
                max: 1.0,
                ..modulator(3)
            },
        ] {
            assert_eq!(set(voice.raw(), Some(&input)).0, StatusCode::InvalidArgument);
            assert!(receiver.is_empty());
        }
        let held = read(voice.raw()).unwrap();
        assert_eq!((held.kind, held.seed), (3, u64::MAX));
        assert_eq!(set(999, None).0, StatusCode::InvalidArgument);
        assert_eq!(
            acacia_audio_voice_get_modulator(voice.raw(), 8, Out::from(&mut no_handle())),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_voice_get_modulator(voice.raw(), 0, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(set(voice.raw(), None), (StatusCode::Ok, no_handle()));
        assert_eq!(handle(voice.raw()), Ok(no_handle()));
    })
    .expect("no world is bound");
    assert_eq!(acacia_audio_get_modulation_latency_frames(), -1);
    let marker = FfiAudioModulatorHandle { id: 7, ..no_handle() };
    assert_eq!(
        kept(marker, |out| acacia_audio_voice_get_modulator(voice.raw(), 0, out)),
        (StatusCode::InternalError, marker)
    );
    assert_eq!(std::mem::size_of::<FfiAudioModulator>(), 80);
}

#[test]
fn modulator_handle_ffi_rejects_stale_forged_and_null_handles_without_mutation() {
    let (mut world, receiver) = super::support::voice_world();
    let clip = AudioClip::buffered(Arc::from([1.0; 128]), 48_000, 1, 128, 128.0 / 48_000.0);
    let voice = AudioState::of_mut(&mut world.resource_mut::<Audio>())
        .play(&clip, &AudioPlayOptions::default())
        .unwrap();
    receiver.recv().unwrap();
    let input = FfiAudioModulator {
        min: 0.5,
        max: 0.5,
        ..modulator(3)
    };
    enter_world(&mut world, |_| {
        let (status, first) = set(voice.raw(), Some(&input));
        assert_eq!(status, StatusCode::Ok);
        assert_ne!(first.id, 0);
        assert_eq!((first.kind, first.owner, first.slot), (0, voice.raw(), 0));
        let (status, second) = set(voice.raw(), Some(&input));
        assert_eq!(status, StatusCode::Ok);
        assert_ne!(first.id, second.id);
        assert_eq!(receiver.try_iter().count(), 2);
        let untouched = modulator(255);
        for handle in [
            first,
            no_handle(),
            FfiAudioModulatorHandle { kind: 255, ..second },
            FfiAudioModulatorHandle {
                owner: voice.raw().wrapping_add(1),
                ..second
            },
            FfiAudioModulatorHandle { slot: 1, ..second },
            FfiAudioModulatorHandle { slot: 255, ..second },
        ] {
            assert_eq!(
                kept(untouched, |out| acacia_audio_modulator_get(Some(&handle), out)),
                (StatusCode::InvalidArgument, untouched)
            );
            assert_eq!(
                acacia_audio_modulator_restart(Some(&handle)),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_audio_modulator_release(Some(&handle)),
                StatusCode::InvalidArgument
            );
            assert!(receiver.is_empty());
        }
        assert_eq!(
            kept(untouched, |out| acacia_audio_modulator_get(None, out)),
            (StatusCode::InvalidArgument, untouched)
        );
        assert_eq!(peek_last_error(), "handle: null pointer");
        assert_eq!(
            acacia_audio_modulator_get(Some(&second), Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out: null pointer");
        let value = definition(second).unwrap();
        assert_eq!((value.kind, value.min), (3, 0.5));
        assert_eq!(set(voice.raw(), None), (StatusCode::Ok, no_handle()));
        assert!(matches!(
            receiver.recv().unwrap(),
            acacia_audio_mixer::command::AudioCommand::SetVoicePreset { modulators, .. } if modulators[0].is_none()
        ));
        assert_eq!(definition(second), Err(StatusCode::InvalidArgument));
        assert!(receiver.is_empty());
    })
    .expect("no world is bound");
    assert_eq!(std::mem::size_of::<FfiAudioModulatorHandle>(), 16);
}
