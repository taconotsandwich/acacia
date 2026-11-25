use super::*;
use acacia_audio_device::{AudioMixer, AudioState};
use acacia_audio_mixer::{command::AudioCommand, config::AudioConfig};
use acacia_ecs::world::World;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

#[test]
fn envelope_controls_and_readings_cross_the_abi() {
    let config = AudioConfig::default();
    let (sender, receiver) = crossbeam_channel::bounded(1);
    let audio = AudioState::new(sender, &config);
    let mut world = World::new();
    world.insert_resource(AudioMixer::new(audio.mixer_parts(), &config).unwrap());
    let mut out = FfiAudioEnvelopeSnapshot {
        level: -1.0,
        sample_rate: 7,
        dsp_sample: 7,
        sequence: 7,
    };
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_mixer_get_envelope(0, Out::from(&mut out)), 0);
        assert_eq!(
            acacia_audio_mixer_start_envelope(0, 0.0, 0.0, 4, 0),
            StatusCode::Ok
        );
        assert_eq!(acacia_audio_mixer_is_envelope_running(0), 1);
        assert_eq!(
            acacia_audio_mixer_start_envelope(0, 0.0, 0.0, 4, 2),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_mixer_start_envelope(0, -1.0, 0.0, 4, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_mixer_start_envelope(0, 0.0, 0.0, 4, 1),
            StatusCode::PoolFull
        );
        let mut analyzer = match receiver.try_recv().unwrap() {
            AudioCommand::SetBusAnalyzer {
                slot,
                analyzer: Some(analyzer),
                ..
            } => {
                assert_eq!(slot, 4 + acacia_audio_pcm::MAX_SUBSCRIPTIONS);
                analyzer
            }
            other => panic!("unexpected {other:?}"),
        };
        analyzer.analyze(
            &[0.5, -1.0, 0.5, -1.0, 0.5, -1.0, 0.5, -1.0],
            2,
            config.sample_rate,
            100,
        );
        assert_eq!(acacia_audio_mixer_get_envelope(0, Out::from(&mut out)), 1);
        assert_eq!(out.level, 1.0, "failed replacement preserves peak mode");
        assert_eq!(out.dsp_sample, 104);
        assert_eq!(out.sequence, 1);
        assert_eq!(out.sample_rate, config.sample_rate);
        assert_eq!(acacia_audio_mixer_reset_envelope(0), StatusCode::Ok);
        analyzer.analyze(&[0.25, 0.25], 2, config.sample_rate, 104);
        assert_eq!(acacia_audio_mixer_get_envelope(0, Out::from(&mut out)), 1);
        assert_eq!(out.level, 0.0);
        assert_eq!(out.sequence, 2);
        assert_eq!(acacia_audio_mixer_stop_envelope(0), StatusCode::Ok);
        assert!(matches!(
            receiver.try_recv().unwrap(),
            AudioCommand::SetBusAnalyzer { analyzer: None, .. }
        ));
        assert_eq!(acacia_audio_mixer_stop_envelope(0), StatusCode::Ok);
        assert!(receiver.is_empty());
        assert_eq!(acacia_audio_mixer_is_envelope_running(0), 0);
        assert_eq!(acacia_audio_mixer_get_envelope(0, Out::from(&mut out)), 0);
        assert_eq!(
            acacia_audio_mixer_reset_envelope(99),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_mixer_get_envelope(0, Out::null()), -1);
        assert_eq!(peek_last_error(), "out: null pointer");
    })
    .expect("no world is bound");
    assert_eq!(acacia_audio_mixer_is_envelope_running(0), FFI_ERROR_BOOL);
    assert_eq!(
        acacia_audio_mixer_stop_envelope(0),
        StatusCode::InternalError
    );
    assert_eq!(acacia_audio_mixer_get_envelope(0, Out::from(&mut out)), -1);
}
