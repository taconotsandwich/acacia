use super::voice_history::{context, playing, record};
use super::*;
use acacia_audio_capture_api::FadeState;
use acacia_audio_clock::AudioScheduledTime;
use acacia_audio_clock::AudioSendTap;
use acacia_audio_core::channels::AudioChannelMixMatrix;
use acacia_audio_core::channels::AudioSpeakerLayout;
use acacia_audio_effects::CurveShape;
use acacia_audio_mixer::mixer::state::reverb_zones::ReverbSends;
use acacia_audio_spatial::spatial::PreparedAttenuation;
use acacia_audio_spatial::{
    SpatialParams, spatial::attenuation::AudioAttenuationMode, spatial::occlusion::AudioOcclusion,
};
use acacia_audio_voice::voice::routing::VoiceSend;
use acacia_audio_voice::voice::source::AudioPlaybackState;

fn restore(original: &Run) -> Run {
    let mut restored = Run::new();
    let voice = record(original)
        .rehost::<MixerHost>()
        .prepare(&AudioSpeakerLayout::stereo(), 48000, &mut context(&restored))
        .unwrap();
    restored.mixer.active_voices.insert(voice);
    restored.mixer.clock.advance(original.mixer.clock.current_samples());
    restored
}

fn compare(mut original: Run, mut restored: Run) {
    original.samples.clear();
    for frames in [1, 17, 71, 103, 411, 1027] {
        original.render(frames);
        restored.render(frames);
        assert_eq!(original.samples, restored.samples, "chunk {frames}");
        let a = original.mixer.active_voices.get(&AudioVoiceId::from_raw(77));
        let b = restored.mixer.active_voices.get(&AudioVoiceId::from_raw(77));
        assert_eq!(a.map(|v| v.state), b.map(|v| v.state));
        assert_eq!(a.map(|v| v.playback_position), b.map(|v| v.playback_position));
        assert_eq!(a.map(|v| v.tail_remaining), b.map(|v| v.tail_remaining));
    }
}

#[test]
fn command_capture_voice_transport_keeps_pending_seeks_scheduled_stops_and_active_stop_fades() {
    for stretch in [false, true] {
        for stopping in [false, true] {
            let mut original = playing(2, stretch);
            original.render(117);
            original
                .audio
                .try_send(AudioCommand::SeekVoice {
                    voice_id: AudioVoiceId::from_raw(77),
                    frame: 113,
                })
                .unwrap();
            original
                .audio
                .try_send(AudioCommand::StopVoiceAt {
                    voice_id: AudioVoiceId::from_raw(77),
                    at: AudioScheduledTime::DspSample(if stopping { 119 } else { 291 }),
                    fade: AudioFade::s_curve(0.004),
                })
                .unwrap();
            original.render(17);
            let saved = record(&original);
            assert!(saved.transport.seek.is_some());
            assert_eq!(saved.transport.stop.as_ref().unwrap().started, stopping);
            assert_eq!(saved.state == AudioPlaybackState::Stopping, stopping);
            let restored = restore(&original);
            compare(original, restored);
        }
    }
}

#[test]
fn command_capture_voice_transport_continues_release_tails() {
    let mut original = playing(2, false);
    original.render(13);
    original
        .audio
        .try_send(AudioCommand::KeyOffVoice {
            voice_id: AudioVoiceId::from_raw(77),
        })
        .unwrap();
    let mut found_tail = false;
    for _ in 0..1000 {
        original.render(1);
        let voice = original.mixer.active_voices.get(&AudioVoiceId::from_raw(77)).unwrap();
        if voice.tail_remaining.is_some() {
            found_tail = true;
            break;
        }
    }
    assert!(found_tail);
    let restored = restore(&original);
    compare(original, restored);
}

#[test]
fn command_capture_voice_routing_keeps_reverb_fades_and_listener_occlusion() {
    let mut original = playing(2, false);
    original.render(17);
    let voice = original
        .mixer
        .active_voices
        .get_mut(&AudioVoiceId::from_raw(77))
        .unwrap();
    voice.listener_occlusion[3] = Some(AudioOcclusion {
        occlusion: 0.31,
        obstruction: 0.79,
    });
    voice.reverb = ReverbSends {
        level: 0.73,
        sends: std::array::from_fn(|index| {
            (index == 0).then_some(VoiceSend {
                bus: AudioBusId::MASTER,
                level: 0.37,
                tap: AudioSendTap::PostFader,
            })
        }),
        fades: std::array::from_fn(|index| {
            if index == 0 {
                FadeState::new_transition(0.13, 0.37, 409, CurveShape::SCurve)
            } else {
                FadeState::new_instant(0.0)
            }
        }),
        fade_seconds: std::array::from_fn(|index| if index == 0 { 0.05 } else { 0.0 }),
        drain_frames: [None; acacia_audio_spatial::MAX_REVERB_BUSES],
    };
    original.render(17);
    let restored = restore(&original);
    assert_eq!(
        original
            .mixer
            .active_voices
            .get(&AudioVoiceId::from_raw(77))
            .unwrap()
            .listener_occlusion,
        restored
            .mixer
            .active_voices
            .get(&AudioVoiceId::from_raw(77))
            .unwrap()
            .listener_occlusion
    );
    compare(original, restored);
}

#[test]
fn command_capture_voice_capture_borrows_matrices_and_custom_attenuation() {
    let mut original = playing(2, false);
    original.render(37);
    let voice = original
        .mixer
        .active_voices
        .get_mut(&AudioVoiceId::from_raw(77))
        .unwrap();
    voice.mix_matrix = Some(
        acacia_audio_core::PreparedMixMatrix::new(
            AudioChannelMixMatrix::new(2, 2, vec![0.3, 0.13, 0.91, 0.71]).unwrap(),
            &original.audio.memory(),
        )
        .unwrap(),
    );
    voice.default_mix_matrix = Some(
        acacia_audio_core::PreparedMixMatrix::new(
            AudioChannelMixMatrix::new(2, 2, vec![0.5, 0.2, 0.7, 0.3]).unwrap(),
            &original.audio.memory(),
        )
        .unwrap(),
    );
    voice.spatial = Some(SpatialParams {
        attenuation_model: PreparedAttenuation::new(
            AudioAttenuationMode::Custom {
                curve: vec![(0.0, 1.0).into(), (13.0, 0.3).into(), (37.0, 0.0).into()],
            },
            &original.audio.memory(),
        )
        .unwrap(),
        ..Default::default()
    });
    let recorded = record(&original);
    let voice = original.mixer.active_voices.get(&AudioVoiceId::from_raw(77)).unwrap();
    assert_eq!(recorded.playback.start.mix_matrix.as_ref(), voice.mix_matrix.as_deref());
    assert_eq!(
        recorded.playback.start.default_mix_matrix.as_ref(),
        voice.default_mix_matrix.as_deref()
    );
    assert_eq!(
        serde_json::to_value(&recorded.playback.start.spatial).unwrap(),
        serde_json::to_value(&voice.spatial).unwrap()
    );
    let restored = restore(&original);
    compare(original, restored);
}

#[test]
fn command_capture_voice_transport_rejects_invalid_stops_occlusion_and_reverb() {
    let mut run = playing(2, false);
    run.render(17);
    run.audio
        .try_send(AudioCommand::StopVoiceAt {
            voice_id: AudioVoiceId::from_raw(77),
            at: AudioScheduledTime::DspSample(313),
            fade: AudioFade::linear(0.003),
        })
        .unwrap();
    run.render(1);
    let saved = record(&run);
    for fault in 0..7 {
        let mut invalid = saved.clone();
        match fault {
            0 => invalid.transport.stop.as_mut().unwrap().fade.seconds = f32::NAN,
            1 => invalid.transport.stop.as_mut().unwrap().fade.seconds = -0.1,
            2 => invalid.reverb.level = f32::INFINITY,
            3 => invalid.reverb.fades[0].current = -0.1,
            4 => {
                invalid.reverb.sends[0] = Some(VoiceSend {
                    bus: AudioBusId::MASTER,
                    level: f32::NAN,
                    tap: AudioSendTap::PostFader,
                })
            }
            5 => {
                invalid.listener_occlusion[7] = Some(AudioOcclusion {
                    occlusion: 1.1,
                    obstruction: 0.0,
                })
            }
            6 => invalid.state = AudioPlaybackState::Invalid,
            _ => unreachable!(),
        }
        assert!(
            invalid
                .rehost::<MixerHost>()
                .prepare(&AudioSpeakerLayout::stereo(), 48000, &mut context(&run))
                .is_err(),
            "fault {fault}"
        );
    }
}
