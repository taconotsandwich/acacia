use super::*;
#[cfg(feature = "dimension-3d")]
use acacia_audio_mixer::state::options::Placement;
use acacia_audio_mixer::state::options::PlayOptions;
use std::sync::Arc;

#[cfg(feature = "dimension-3d")]
#[test]
fn moving_active_and_scheduled_voices_preserves_spatial_settings_without_callback_allocations() {
    for start_at in [None, Some(1)] {
        let config = acacia_audio_mixer::config::AudioConfig::default();
        let (sender, receiver) = crossbeam_channel::bounded(8);
        let mut audio = AudioState::new(sender, &config);
        let mut mixer = crate::MixerEngine::new_from_config(&config);
        let clip = AudioClip::buffered(Arc::from([0.25; 480]), 48_000, 1, 480, 0.01);
        let cone = acacia_audio_spatial::spatial::cone::DirectionalCone {
            inner_angle: 30.0,
            outer_angle: 90.0,
            outer_gain: 0.2,
            ..Default::default()
        };
        let occlusion = acacia_audio_spatial::spatial::occlusion::OcclusionParams {
            occlusion: 0.7,
            obstruction: 0.3,
        };
        let attenuation = acacia_audio_spatial::spatial::attenuation::Attenuation {
            min_distance: 2.0,
            max_distance: 20.0,
            model: acacia_audio_spatial::spatial::attenuation::AttenuationModel::Custom {
                curve: vec![(0.0, 1.0), (1.0, 0.0)],
            },
        };
        let voice = audio
            .play(
                &clip,
                &PlayOptions {
                    placement: Some(Placement::At3D(Vec3::Z)),
                    cone: Some(cone),
                    occlusion,
                    attenuation: Some(attenuation.clone()),
                    start_at: start_at.map(Into::into),
                    ..Default::default()
                },
            )
            .unwrap();
        mixer.apply_command(receiver.recv().unwrap()).unwrap();
        audio
            .set_placement(voice, Placement::At3D(Vec3::X))
            .unwrap();
        let command = receiver.recv().unwrap();
        let operations =
            acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
                mixer.apply_command(command).unwrap();
                mixer.advance_clock(1);
                mixer.dispatch_scheduled();
            });
        assert_eq!(operations.allocations, 0);
        assert_eq!(operations.deallocations, 0);
        let spatial = mixer
            .active_voices
            .iter()
            .next()
            .unwrap()
            .spatial
            .as_ref()
            .unwrap();
        assert_eq!(spatial.position, Vec3::X);
        assert_eq!(spatial.cone, Some(cone));
        assert_eq!(spatial.occlusion, occlusion);
        assert_eq!(spatial.min_distance, attenuation.min_distance);
        assert_eq!(spatial.max_distance, attenuation.max_distance);
        assert_eq!(spatial.attenuation_model, attenuation.model);

        let changed_cone = acacia_audio_spatial::spatial::cone::DirectionalCone {
            outer_gain: 0.5,
            ..cone
        };
        let changed_occlusion = acacia_audio_spatial::spatial::occlusion::OcclusionParams {
            occlusion: 0.2,
            obstruction: 0.8,
        };
        audio.set_cone(voice, Some(changed_cone)).unwrap();
        audio.set_occlusion(voice, changed_occlusion).unwrap();
        let operations =
            acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
                for command in receiver.try_iter() {
                    mixer.apply_command(command).unwrap();
                }
            });
        assert_eq!(operations.allocations, 0);
        assert_eq!(operations.deallocations, 0);
        let spatial = mixer
            .active_voices
            .iter()
            .next()
            .unwrap()
            .spatial
            .as_ref()
            .unwrap();
        assert_eq!(spatial.cone, Some(changed_cone));
        assert_eq!(spatial.occlusion, changed_occlusion);
        assert_eq!(spatial.attenuation_model, attenuation.model);
        audio.set_cone(voice, None).unwrap();
        mixer.apply_command(receiver.recv().unwrap()).unwrap();
        assert!(
            mixer
                .active_voices
                .iter()
                .next()
                .unwrap()
                .spatial
                .as_ref()
                .unwrap()
                .cone
                .is_none()
        );
    }
}

#[test]
fn spatial_controls_reject_invalid_values_and_report_backpressure() {
    let config = acacia_audio_mixer::config::AudioConfig::default();
    let (sender, receiver) = crossbeam_channel::bounded(1);
    let mut audio = AudioState::new(sender, &config);
    let clip = AudioClip::buffered(Arc::from([0.25; 480]), 48_000, 1, 480, 0.01);
    let voice = audio.play(&clip, &PlayOptions::default()).unwrap();
    assert!(matches!(
        audio.set_cone(voice, None),
        Err(AudioError::CommandQueueFull)
    ));
    receiver.recv().unwrap();
    assert!(
        audio
            .set_cone(
                voice,
                Some(acacia_audio_spatial::spatial::cone::DirectionalCone {
                    inner_angle: 361.0,
                    ..Default::default()
                })
            )
            .is_err()
    );
    assert!(
        audio
            .set_occlusion(
                voice,
                acacia_audio_spatial::spatial::occlusion::OcclusionParams {
                    occlusion: f32::NAN,
                    obstruction: 0.0
                }
            )
            .is_err()
    );
    assert!(receiver.is_empty());
    assert!(matches!(
        audio.set_cone(VoiceId(u32::MAX), None),
        Err(AudioError::NoVoiceSlot)
    ));
}

#[test]
fn fade_factories_keep_the_requested_shape() {
    assert_eq!(
        Fade::ease_in(0.5).shape,
        acacia_audio_mixer::voice::fade::FadeShape::EaseIn
    );
    assert_eq!(
        Fade::ease_out(0.5).shape,
        acacia_audio_mixer::voice::fade::FadeShape::EaseOut
    );
    assert_eq!(
        Fade::s_curve(0.5).shape,
        acacia_audio_mixer::voice::fade::FadeShape::SCurve
    );
}

#[test]
fn play_rejects_sources_above_the_channel_limit_before_enqueueing() {
    let config = acacia_audio_mixer::config::AudioConfig::default();
    let (sender, receiver) = crossbeam_channel::bounded(1);
    let mut state = AudioState::new(sender, &config);
    let clip = AudioClip::buffered(vec![0.0; 65].into(), 48_000, 65, 1, 0.0);

    let error = state.play(&clip, &PlayOptions::default()).unwrap_err();

    assert!(matches!(
        error,
        AudioError::TooManyChannels {
            channels: 65,
            max_channels: 64
        }
    ));
    assert!(receiver.is_empty());
    assert_eq!(state.diagnostics().voices_rejected, 1);
}

#[test]
fn play_rejects_five_times_source_rate_before_enqueueing() {
    let config = acacia_audio_mixer::config::AudioConfig::default();
    let (sender, receiver) = crossbeam_channel::bounded(1);
    let mut state = AudioState::new(sender, &config);
    let clip = AudioClip::buffered(vec![0.0].into(), 240_000, 1, 1, 0.0);

    let error = state.play(&clip, &PlayOptions::default()).unwrap_err();

    assert!(matches!(
        error,
        AudioError::SampleRateRatioExceeded {
            ratio,
            max_ratio: 4.0
        } if ratio == 5.0
    ));
    assert!(receiver.is_empty());
    assert_eq!(state.diagnostics().voices_rejected, 1);
}

#[test]
fn stop_at_sends_the_clock_sample_and_leaves_the_mirror_playing() {
    let config = acacia_audio_mixer::config::AudioConfig::default();
    let (sender, receiver) = crossbeam_channel::bounded(8);
    let mut state = AudioState::new(sender, &config);
    let clip = AudioClip::buffered(Arc::from([0.25; 480]), 48_000, 1, 480, 0.01);
    let voice = state.play(&clip, &PlayOptions::default()).unwrap();
    while receiver.try_recv().is_ok() {}

    state
        .stop_at(voice, (96_000).into(), Fade::linear(0.5))
        .unwrap();

    match receiver.recv().unwrap() {
        AudioCommand::StopVoiceAt {
            voice_id,
            at: dsp_sample,
            fade,
        } => {
            assert_eq!(voice_id, voice);
            assert_eq!(dsp_sample.dsp_sample(), 96_000);
            assert_eq!(fade, Fade::linear(0.5));
        }
        _ => panic!("expected a scheduled stop"),
    }
    assert_eq!(state.voice_state(voice), VoiceState::Playing);
}
