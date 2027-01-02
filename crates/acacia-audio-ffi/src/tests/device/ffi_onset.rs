use super::*;
#[cfg(feature = "analysis")]
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_scripting_core::error_buffer::peek_last_error;

/// A snapshot no read writes, to tell a written one apart.
const UNWRITTEN: FfiAudioOnsetSnapshot = FfiAudioOnsetSnapshot {
    flux: -1.0,
    threshold: -1.0,
    rms: -1.0,
    sample_rate: 7,
    dsp_sample: 7,
    sequence: 7,
    onset_count: 7,
    last_onset_sample: 7,
    dropped_events: 7,
};

/// An event no poll writes, to tell a consumed one apart.
const NO_EVENT: FfiAudioOnsetEvent = FfiAudioOnsetEvent {
    dsp_sample: 7,
    strength: -1.0,
    sample_rate: 7,
};

#[cfg(feature = "analysis")]
#[test]
fn onset_lifecycle_snapshot_and_event_queue_cross_the_abi() {
    use acacia_audio_device::{AudioMixer, AudioState};
    use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings};
    use acacia_ecs::world::World;
    use acacia_scripting_core::ffi::world_ptr::enter_world;

    let config = AudioMixerSettings::default();
    let (sender, receiver) = crossbeam_channel::bounded(1);
    let audio = AudioState::new(sender, &config);
    let mut world = World::new();
    world.insert_resource(AudioMixer::new(audio.mixer_parts(), &config).unwrap());
    let start = || acacia_audio_mixer_start_onset(0, 1024, 256, 1.5, 200.0, 50.0, -60.0, 8);
    let mut event = NO_EVENT;
    enter_world(&mut world, |scope| {
        assert_eq!(start(), StatusCode::Ok);
        assert_eq!(start(), StatusCode::PoolFull);
        assert_eq!(acacia_audio_mixer_is_onset_running(0), 1);
        let mut out = UNWRITTEN;
        assert_eq!(acacia_audio_mixer_get_onset(0, Out::from(&mut out)), 0);
        assert_eq!(out, UNWRITTEN);
        let mut analyzer = match receiver.try_recv().unwrap() {
            AudioCommand::SetBusAnalyzer {
                slot,
                analyzer: Some(analyzer),
                ..
            } => {
                assert_eq!(slot, 5 + acacia_audio_pcm::MAX_SUBSCRIPTIONS);
                analyzer
            }
            other => panic!("unexpected {other:?}"),
        };
        let mut pcm = vec![0.0; 8192];
        for (i, value) in pcm[2048..4096].iter_mut().enumerate() {
            *value = 0.5 * (std::f32::consts::TAU * 1000.0 * i as f32 / config.sample_rate as f32).sin();
        }
        analyzer.analyze(&pcm, 1, config.sample_rate, 100);
        assert_eq!(acacia_audio_mixer_get_onset(0, Out::from(&mut out)), 1);
        let rust = scope.with_mut(|world| {
            world
                .resource::<AudioMixer>()
                .onset(acacia_audio_core::AudioBusId::MASTER)
                .unwrap()
        });
        assert_eq!(out.flux, rust.flux);
        assert_eq!(out.threshold, rust.threshold);
        assert_eq!(out.rms, rust.rms);
        assert_eq!(out.dsp_sample, 8292);
        assert_eq!(out.sequence, 32);
        assert_eq!(out.onset_count, 1);
        assert_eq!(out.last_onset_sample, rust.last_onset_sample);
        assert_eq!(out.dropped_events, 0);
        assert_eq!(acacia_audio_mixer_poll_onset(0, Out::null()), -1);
        assert_eq!(peek_last_error(), "out: null pointer");
        assert_eq!(acacia_audio_mixer_poll_onset(0, Out::from(&mut event)), 1);
        assert_eq!(event.dsp_sample, rust.last_onset_sample);
        assert!(event.strength > 0.0);
        assert_eq!(acacia_audio_mixer_poll_onset(0, Out::from(&mut event)), 0);
        assert_eq!(acacia_audio_mixer_reset_onset(0), StatusCode::Ok);
        analyzer.analyze(&[0.0; 256], 1, config.sample_rate, 8292);
        let onset_count = scope.with_mut(|world| {
            world
                .resource::<AudioMixer>()
                .onset(acacia_audio_core::AudioBusId::MASTER)
                .unwrap()
                .onset_count
        });
        assert_eq!(onset_count, 0);
        assert_eq!(acacia_audio_mixer_stop_onset(0), StatusCode::Ok);
        assert!(matches!(
            receiver.try_recv().unwrap(),
            AudioCommand::SetBusAnalyzer { analyzer: None, .. }
        ));
        assert_eq!(acacia_audio_mixer_stop_onset(0), StatusCode::Ok);
        assert_eq!(acacia_audio_mixer_is_onset_running(0), 0);
        assert_eq!(acacia_audio_mixer_reset_onset(99), StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
    assert_eq!(start(), StatusCode::InternalError);
    assert_eq!(acacia_audio_mixer_poll_onset(0, Out::from(&mut event)), -1);
}

#[cfg(not(feature = "analysis"))]
#[test]
fn disabled_onset_exports_identify_the_feature() {
    assert_eq!(
        acacia_audio_mixer_start_onset(0, 1024, 256, 1.5, 200.0, 50.0, -60.0, 8),
        StatusCode::InvalidArgument
    );
    assert_eq!(acacia_audio_mixer_stop_onset(0), StatusCode::InvalidArgument);
    assert_eq!(acacia_audio_mixer_reset_onset(0), StatusCode::InvalidArgument);
    assert_eq!(acacia_audio_mixer_is_onset_running(0), FFI_ERROR_BOOL);
    let mut snapshot = UNWRITTEN;
    let mut event = NO_EVENT;
    assert_eq!(acacia_audio_mixer_get_onset(0, Out::from(&mut snapshot)), -1);
    assert_eq!(acacia_audio_mixer_poll_onset(0, Out::from(&mut event)), -1);
    assert!(peek_last_error().contains("audio_analysis"));
    assert_eq!((snapshot, event), (UNWRITTEN, NO_EVENT));
}
