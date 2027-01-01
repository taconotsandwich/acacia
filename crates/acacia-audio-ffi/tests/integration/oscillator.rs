use acacia_audio::{Audio, AudioCommand, AudioVoiceId, engine::AudioState};
use acacia_audio_core::engine::RawId as _;
use acacia_audio_ffi::ffi_types::FfiAudioOscillatorOptions;
use acacia_audio_ffi::*;
use acacia_ecs::{WorldTransform2D, WorldTransform3D};
use acacia_ffi_abi::{In, Out};
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::support::kept;

fn options() -> FfiAudioOscillatorOptions {
    FfiAudioOscillatorOptions {
        frequency: 440.0,
        noise_seed: 17,
        waveform: 0,
    }
}

/// Start `oscillator` with default play options, no spatializer and no preset.
fn play(oscillator: In<'_, FfiAudioOscillatorOptions>, out: Out<'_, u32>) -> StatusCode {
    // SAFETY: the spatializer name, the markers and the curve are null with zero lengths.
    unsafe {
        acacia_audio_play_oscillator(
            oscillator,
            None,
            std::ptr::null(),
            0,
            None,
            std::ptr::null(),
            0,
            None,
            None,
            None,
            std::ptr::null(),
            0,
            out,
        )
    }
}

fn play_with_placement(placement: acacia_audio_ffi::ffi_types::FfiAudioPlacement, out: Out<'_, u32>) -> StatusCode {
    let play_options = FfiAudioPlayOptions {
        flags: 1 << 18,
        placement,
        ..Default::default()
    };
    // SAFETY: the spatializer name, the markers and the curve are null with zero lengths.
    unsafe {
        acacia_audio_play_oscillator(
            Some(&options()),
            Some(&play_options),
            std::ptr::null(),
            0,
            None,
            std::ptr::null(),
            0,
            None,
            None,
            None,
            std::ptr::null(),
            0,
            out,
        )
    }
}

fn play_at(kind: u8, x: f32, out: Out<'_, u32>) -> StatusCode {
    play_with_placement(
        acacia_audio_ffi::ffi_types::FfiAudioPlacement {
            x,
            y: 2.0,
            z: 3.0,
            kind,
            ..Default::default()
        },
        out,
    )
}

fn play_attached(entity: FfiEntity, kind: u8, out: Out<'_, u32>) -> StatusCode {
    play_with_placement(
        acacia_audio_ffi::ffi_types::FfiAudioPlacement {
            entity,
            kind,
            ..Default::default()
        },
        out,
    )
}

#[test]
fn oscillator_ffi_roundtrips_and_preserves_state_on_failed_retunes() {
    let (mut world, rx) = super::support::audio_world_with_queue_capacity(1);
    rx.try_iter().for_each(drop);
    let mut voice = 0;
    let value = enter_world(&mut world, |_| {
        let mut value = options();
        assert_eq!(play(Some(&value), Out::from(&mut voice)), StatusCode::Ok);
        let updated = FfiAudioOscillatorOptions {
            frequency: 880.0,
            waveform: 3,
            noise_seed: 99,
        };
        assert_eq!(
            acacia_audio_voice_set_oscillator(voice, Some(&updated)),
            StatusCode::PoolFull
        );
        assert_eq!(
            acacia_audio_voice_get_oscillator(voice, Out::from(&mut value)),
            StatusCode::Ok
        );
        assert_eq!(value.frequency, 440.0);
        let command = rx.recv().unwrap();
        assert!(
            matches!(command, AudioCommand::PlayOscillator { voice_id, .. } if voice_id == AudioVoiceId::from_raw(voice))
        );
        assert_eq!(
            acacia_audio_voice_set_oscillator(voice, Some(&updated)),
            StatusCode::Ok
        );
        assert!(
            matches!(rx.recv().unwrap(), AudioCommand::SetOscillator { oscillator, .. } if oscillator.frequency == 880.0)
        );
        assert_eq!(
            acacia_audio_voice_get_oscillator(voice, Out::from(&mut value)),
            StatusCode::Ok
        );
        assert_eq!(
            (value.frequency, value.waveform, value.noise_seed),
            (880.0, 3, 99)
        );
        for frequency in [0.0, -1.0, f64::NAN, f64::INFINITY, 24_000.0] {
            let invalid = FfiAudioOscillatorOptions { frequency, ..value };
            assert_eq!(
                acacia_audio_voice_set_oscillator(voice, Some(&invalid)),
                StatusCode::InvalidArgument
            );
        }
        assert_eq!(
            acacia_audio_voice_set_oscillator(voice, None),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_voice_get_oscillator(voice, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            play(None, Out::from(&mut voice)),
            StatusCode::InvalidArgument
        );
        assert_eq!(play(Some(&value), Out::null()), StatusCode::InvalidArgument);
        assert_eq!(
            acacia_audio_voice_set_oscillator(999, Some(&value)),
            StatusCode::InvalidArgument
        );
        let invalid = FfiAudioOscillatorOptions {
            waveform: 5,
            ..value
        };
        assert_eq!(
            play(Some(&invalid), Out::from(&mut voice)),
            StatusCode::InvalidArgument
        );
        value
    })
    .expect("no world is bound");
    assert_eq!(
        AudioState::of(&world.resource::<Audio>())
            .oscillator(AudioVoiceId::from_raw(voice))
            .unwrap()
            .frequency,
        880.0
    );
    assert!(rx.is_empty());
    assert_eq!(
        kept(voice, |out| play(Some(&value), out)),
        (StatusCode::InternalError, voice)
    );
}

#[test]
fn oscillator_ffi_creates_fixed_and_attached_spatial_voices_atomically() {
    let (mut world, rx) = super::support::source_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let native_entity = acacia_core::Entity::from(entity);
        scope.with_mut(|world| {
            world.add_component(native_entity, WorldTransform3D::default());
            world.add_component(native_entity, WorldTransform2D::default());
        });
        use acacia_audio_ffi::device::placement::{
            PLACEMENT_AT_2D, PLACEMENT_AT_3D, PLACEMENT_ATTACHED_2D, PLACEMENT_ATTACHED_3D,
        };
        let mut voice = 0;
        for (at_kind, attached_kind, expected_z) in [
            (PLACEMENT_AT_2D, PLACEMENT_ATTACHED_2D, 0.0),
            (PLACEMENT_AT_3D, PLACEMENT_ATTACHED_3D, 3.0),
        ] {
            assert_eq!(play_at(at_kind, 1.0, Out::from(&mut voice)), StatusCode::Ok);
            let AudioCommand::PlayOscillator { start, .. } = rx.recv().unwrap() else {
                panic!("missing start")
            };
            assert_eq!(start.spatial.unwrap().position, glam::Vec3::new(1.0, 2.0, expected_z));
            assert_eq!(
                play_attached(entity, attached_kind, Out::from(&mut voice)),
                StatusCode::Ok
            );
            assert!(
                matches!(rx.recv().unwrap(), AudioCommand::PlayOscillator { start, .. } if start.spatial.is_some())
            );
        }
        for (kind, x) in [(0, 0.0), (PLACEMENT_AT_2D, f32::NAN), (PLACEMENT_AT_3D, f32::INFINITY)] {
            assert_eq!(play_at(kind, x, Out::from(&mut voice)), StatusCode::InvalidArgument);
        }
        let unplaced = acacia_entity_create();
        assert_eq!(
            play_attached(unplaced, PLACEMENT_ATTACHED_3D, Out::from(&mut voice)),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
    assert_eq!(
        AudioState::of(&world.resource::<Audio>()).tracked_audio_sources.len(),
        2
    );
    assert!(rx.is_empty());
}

#[test]
fn oscillator_phase_reset_validates_voice_phase_and_command_capacity() {
    let (mut world, rx) = super::support::audio_world_with_queue_capacity(1);
    rx.try_iter().for_each(drop);
    let mut voice = 0;
    enter_world(&mut world, |_| {
        assert_eq!(play(Some(&options()), Out::from(&mut voice)), StatusCode::Ok);
        assert_eq!(
            acacia_audio_voice_reset_oscillator_phase(voice, 0.25),
            StatusCode::PoolFull
        );
        assert!(matches!(
            rx.recv().unwrap(),
            AudioCommand::PlayOscillator { .. }
        ));
        for phase in [-0.1, 1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(
                acacia_audio_voice_reset_oscillator_phase(voice, phase),
                StatusCode::InvalidArgument
            );
        }
        assert_eq!(
            acacia_audio_voice_reset_oscillator_phase(999, 0.0),
            StatusCode::InvalidArgument
        );
        assert!(rx.is_empty());
        assert_eq!(
            acacia_audio_voice_reset_oscillator_phase(voice, 0.25),
            StatusCode::Ok
        );
        assert!(
            matches!(rx.recv().unwrap(), AudioCommand::ResetOscillatorPhase { voice_id, phase: 0.25 } if voice_id == AudioVoiceId::from_raw(voice))
        );
        assert!(rx.is_empty());
    })
    .expect("no world is bound");
    assert_eq!(
        acacia_audio_voice_reset_oscillator_phase(voice, 0.0),
        StatusCode::InternalError
    );
}
