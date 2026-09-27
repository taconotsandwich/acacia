use std::sync::Arc;

use acacia_audio::ffi::{
    acacia_audio_voice_get_volume_modulator, acacia_audio_voice_set_volume_modulator,
};
use acacia_audio::{AudioClip, AudioState, PlayOptions};
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiAudioVolumeModulator, StatusCode};

use super::support::kept;

/// A modulator of `kind` with every other field zero.
fn modulator(kind: u8) -> FfiAudioVolumeModulator {
    FfiAudioVolumeModulator {
        seed: 0,
        kind,
        waveform: 0,
        reserved: 0,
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

fn read(voice: u32) -> Result<FfiAudioVolumeModulator, StatusCode> {
    let mut out = modulator(0);
    match acacia_audio_voice_get_volume_modulator(voice, 0, Out::from(&mut out)) {
        StatusCode::Ok => Ok(out),
        status => Err(status),
    }
}

#[test]
fn volume_modulator_ffi_copies_all_kinds_and_rejects_invalid_edits() {
    let (mut world, receiver) = super::support::voice_world();
    let clip = AudioClip::buffered(Arc::from([1.0; 128]), 48_000, 1, 128, 128.0 / 48_000.0);
    let voice = world
        .resource_mut::<AudioState>()
        .play(&clip, &PlayOptions::default())
        .unwrap();
    receiver.recv().unwrap();
    enter_world(&mut world, |_| {
        assert_eq!(read(voice.0).unwrap().kind, 0);
        for input in [
            FfiAudioVolumeModulator {
                waveform: 2,
                rate_hz: 7.0,
                phase: 0.25,
                min: 0.1,
                max: 0.9,
                ..modulator(1)
            },
            FfiAudioVolumeModulator {
                attack: 0.01,
                hold: 0.02,
                decay: 0.03,
                sustain: 0.5,
                release: 0.04,
                ..modulator(2)
            },
            FfiAudioVolumeModulator {
                seed: u64::MAX,
                min: 0.2,
                max: 0.8,
                rate_hz: 5.0,
                ..modulator(3)
            },
        ] {
            assert_eq!(
                acacia_audio_voice_set_volume_modulator(voice.0, 0, Some(&input)),
                StatusCode::Ok
            );
            receiver.recv().unwrap();
            assert_eq!(read(voice.0), Ok(input));
        }
        for input in [
            modulator(255),
            FfiAudioVolumeModulator {
                waveform: 4,
                rate_hz: 1.0,
                ..modulator(1)
            },
            FfiAudioVolumeModulator {
                rate_hz: f32::NAN,
                ..modulator(1)
            },
            FfiAudioVolumeModulator {
                release: -1.0,
                ..modulator(2)
            },
            FfiAudioVolumeModulator {
                min: 2.0,
                max: 1.0,
                ..modulator(3)
            },
        ] {
            assert_eq!(
                acacia_audio_voice_set_volume_modulator(voice.0, 0, Some(&input)),
                StatusCode::InvalidArgument
            );
            assert!(receiver.is_empty());
        }
        let held = read(voice.0).unwrap();
        assert_eq!((held.kind, held.seed), (3, u64::MAX));
        assert_eq!(
            acacia_audio_voice_set_volume_modulator(voice.0, 8, None),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_voice_set_volume_modulator(999, 0, None),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_voice_get_volume_modulator(voice.0, 0, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_voice_set_volume_modulator(voice.0, 0, None),
            StatusCode::Ok
        );
        assert_eq!(read(voice.0).map(|cleared| cleared.kind), Ok(0));
    })
    .expect("no world is bound");
    assert_eq!(
        kept(modulator(7), |out| acacia_audio_voice_get_volume_modulator(
            voice.0, 0, out
        )),
        (StatusCode::InternalError, modulator(7))
    );
    assert_eq!(std::mem::size_of::<FfiAudioVolumeModulator>(), 48);
}
