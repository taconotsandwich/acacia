use super::*;
use crate::device::options::{FfiAudioPlayOptions, resolve_play_options};
use acacia_audio_core::AudioClip;
use acacia_audio_mixer::{command::AudioCommand, config::AudioConfig, state::options::PlayOptions};
use acacia_audio_voice::voice::time_stretch::TimeStretchOptions;
use acacia_audio_voice::voice::time_stretch::TimeStretchQuality;
use acacia_ecs::world::World;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

#[test]
fn time_stretch_ffi_validates_options_and_preserves_state_on_queue_failure() {
    let config = AudioConfig::default();
    let (tx, rx) = crossbeam_channel::bounded(1);
    let mut state = AudioState::new(tx, &config);
    let clip = AudioClip::buffered(vec![0.0; 48_000].into(), 48_000, 1, 48_000, 1.0);
    let voice = state.play(&clip, &PlayOptions::default()).unwrap();
    rx.try_recv().unwrap();
    let mut world = World::new();
    world.insert_resource(state);
    let (mut tempo, mut transpose, mut quality) = (0.0_f32, 0.0_f32, 255_u8);
    let mut lookahead = 123_u32;
    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_audio_voice_get_time_stretch_lookahead(voice.0, Out::from(&mut lookahead)),
            StatusCode::Ok
        );
        assert_eq!(lookahead, 0);
        for (tempo, transpose, quality) in [
            (f32::NAN, 0.0, 1),
            (0.1, 0.0, 1),
            (1.0, 25.0, 1),
            (1.0, 0.0, 255),
        ] {
            assert_eq!(
                acacia_audio_voice_set_time_stretch(voice.0, tempo, transpose, quality),
                StatusCode::InvalidArgument
            );
            assert!(rx.is_empty());
        }
        assert_eq!(
            acacia_audio_voice_set_time_stretch(voice.0, 0.75, 7.0, 0),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_voice_get_time_stretch(
                voice.0,
                Out::from(&mut tempo),
                Out::from(&mut transpose),
                Out::from(&mut quality),
            ),
            StatusCode::Ok
        );
        assert_eq!((tempo, transpose, quality), (0.75, 7.0, 0));
        assert_eq!(
            acacia_audio_voice_set_tempo(voice.0, 1.5),
            StatusCode::PoolFull
        );
        let kept = scope.with_mut(|world| {
            world
                .resource::<AudioState>()
                .time_stretch(voice)
                .unwrap()
                .tempo
        });
        assert_eq!(kept, 0.75);
        assert!(matches!(
            rx.try_recv().unwrap(),
            AudioCommand::SetVoiceTimeStretch {
                prepared: Some(_),
                ..
            }
        ));
        assert_eq!(
            acacia_audio_voice_get_time_stretch_lookahead(voice.0, Out::from(&mut lookahead)),
            StatusCode::Ok
        );
        assert_eq!(
            lookahead,
            TimeStretchQuality::LowLatency.max_lookahead_frames()
        );
        assert_eq!(
            acacia_audio_voice_set_time_stretch(voice.0, 0.75, 7.0, 2),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_voice_set_transpose_semitones(voice.0, -12.0),
            StatusCode::Ok
        );
        assert!(matches!(
            rx.try_recv().unwrap(),
            AudioCommand::SetVoiceTimeStretch { prepared: None, .. }
        ));
        let transposed = scope.with_mut(|world| {
            world
                .resource::<AudioState>()
                .time_stretch(voice)
                .unwrap()
                .transpose_semitones
        });
        assert_eq!(transposed, -12.0);
        assert_eq!(
            acacia_audio_voice_get_time_stretch(
                voice.0,
                Out::null(),
                Out::from(&mut transpose),
                Out::from(&mut quality),
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "tempo: null pointer");
        assert_eq!(
            acacia_audio_voice_get_time_stretch_lookahead(voice.0, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn playback_time_stretch_options_have_explicit_flags_and_validate_the_quality() {
    let resolve = |ffi: &FfiAudioPlayOptions| {
        resolve_play_options(
            Some(ffi),
            &[],
            None,
            &[],
            Default::default(),
            None,
            None,
            &[],
            None,
            false,
            &acacia_audio_core::AudioMemory::default(),
        )
    };
    let mut ffi = FfiAudioPlayOptions {
        flags: 1 << 15,
        tempo: 1.5,
        transpose_semitones: -7.0,
        time_stretch_quality: 2,
        ..Default::default()
    };
    let options = resolve(&ffi).unwrap();
    assert_eq!(
        options.time_stretch,
        TimeStretchOptions {
            tempo: 1.5,
            transpose_semitones: -7.0,
            quality: TimeStretchQuality::HighQuality,
        }
    );
    ffi.time_stretch_quality = 255;
    assert!(resolve(&ffi).is_err());
    ffi.flags = 0;
    assert_eq!(
        resolve(&ffi).unwrap().time_stretch,
        TimeStretchOptions::default()
    );
}

#[test]
fn source_processing_defaults_can_be_overridden_with_explicit_unity_options() {
    let source = acacia_audio_mixer::components::AudioSourceSettings {
        time_stretch: TimeStretchOptions {
            tempo: 0.75,
            transpose_semitones: 7.0,
            quality: TimeStretchQuality::LowLatency,
        },
        ..Default::default()
    };
    let resolve = |options: Option<&FfiAudioPlayOptions>| {
        resolve_play_options(
            options,
            &[],
            None,
            &[],
            Default::default(),
            None,
            None,
            &[],
            Some((&source).into()),
            false,
            &acacia_audio_core::AudioMemory::default(),
        )
    };
    let inherited = resolve(None).unwrap();
    assert_eq!(inherited.time_stretch, source.time_stretch);
    let mut explicit = FfiAudioPlayOptions::default();
    assert_eq!(
        resolve(Some(&explicit)).unwrap().time_stretch,
        source.time_stretch
    );
    explicit.flags = 1 << 15;
    explicit.tempo = 1.0;
    explicit.time_stretch_quality = 1;
    let override_options = resolve(Some(&explicit)).unwrap();
    assert_eq!(override_options.time_stretch, TimeStretchOptions::default());
    assert_eq!(source.time_stretch.tempo, 0.75);
}
