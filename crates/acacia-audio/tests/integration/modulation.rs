use std::sync::Arc;

use acacia_audio::dsp::Limiter;
use acacia_audio::ffi::{
    acacia_audio_get_modulation_latency_frames, acacia_audio_voice_get_modulator,
    acacia_audio_voice_set_modulator,
};
use acacia_audio::{AudioClip, AudioState, DspEffectKind, PlayOptions};
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiAudioModulator, StatusCode};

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

fn read(voice: u32) -> Result<FfiAudioModulator, StatusCode> {
    let mut out = modulator(0);
    match acacia_audio_voice_get_modulator(voice, 0, Out::from(&mut out)) {
        StatusCode::Ok => Ok(out),
        status => Err(status),
    }
}

#[test]
fn modulator_ffi_copies_all_kinds_and_rejects_invalid_edits() {
    let (mut world, receiver) = super::support::voice_world();
    let clip = AudioClip::buffered(Arc::from([1.0; 128]), 48_000, 1, 128, 128.0 / 48_000.0);
    let voice = world
        .resource_mut::<AudioState>()
        .play(&clip, &PlayOptions::default())
        .unwrap();
    receiver.recv().unwrap();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_get_modulation_latency_frames(), 512);
        assert_eq!(read(voice.0).unwrap().kind, 0);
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
                target_effect: DspEffectKind::Gain as u8,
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
            assert_eq!(
                acacia_audio_voice_set_modulator(voice.0, 0, Some(&input)),
                StatusCode::Ok
            );
            let acacia_audio::AudioCommand::SetVoiceModulator {
                modulator: Some(definition),
                prepared,
                ..
            } = receiver.recv().unwrap()
            else {
                panic!("expected modulator");
            };
            assert_eq!(
                prepared.is_some(),
                input.target == 5 && !transposition_prepared
            );
            transposition_prepared |= prepared.is_some();
            assert_eq!(definition.combination as u8, input.combination);
            assert_eq!(read(voice.0), Ok(input));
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
                target_effect: DspEffectKind::Gain as u8,
                target_parameter: 1,
                ..modulator(3)
            },
            FfiAudioModulator {
                target: 3,
                combination: 1,
                target_effect: DspEffectKind::Gain as u8,
                target_slot: 8,
                ..modulator(3)
            },
            FfiAudioModulator {
                target: 3,
                combination: 1,
                target_effect: DspEffectKind::Limiter as u8,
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
            assert_eq!(
                acacia_audio_voice_set_modulator(voice.0, 0, Some(&input)),
                StatusCode::InvalidArgument
            );
            assert!(receiver.is_empty());
        }
        let held = read(voice.0).unwrap();
        assert_eq!((held.kind, held.seed), (3, u64::MAX));
        assert_eq!(
            acacia_audio_voice_set_modulator(voice.0, 8, None),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_voice_set_modulator(999, 0, None),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_voice_get_modulator(voice.0, 0, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_voice_set_modulator(voice.0, 0, None),
            StatusCode::Ok
        );
        assert_eq!(read(voice.0).map(|cleared| cleared.kind), Ok(0));
    })
    .expect("no world is bound");
    assert_eq!(acacia_audio_get_modulation_latency_frames(), -1);
    assert_eq!(
        kept(modulator(7), |out| acacia_audio_voice_get_modulator(
            voice.0, 0, out
        )),
        (StatusCode::InternalError, modulator(7))
    );
    assert_eq!(std::mem::size_of::<FfiAudioModulator>(), 80);
}
