use super::*;
use acacia_audio_clock::AudioFade;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_spatial::AudioAttenuationMode;
use acacia_audio_spatial::SpatialParams;
use acacia_core::Vector3;

#[test]
fn spatial_params_default_position_is_zero() {
    let params: SpatialParams = SpatialParams::default();
    assert_eq!(params.position, Vec3::ZERO);
}

#[test]
fn spatial_params_default_velocity_is_zero() {
    let params: SpatialParams = SpatialParams::default();
    assert_eq!(params.velocity, Vec3::ZERO);
}

#[test]
fn spatial_params_default_min_distance_is_one() {
    let params: SpatialParams = SpatialParams::default();
    assert!((params.min_distance - 1.0).abs() < f32::EPSILON);
}

#[test]
fn spatial_params_default_max_distance_is_100() {
    let params: SpatialParams = SpatialParams::default();
    assert!((params.max_distance - 100.0).abs() < f32::EPSILON);
}

#[test]
fn spatial_params_default_attenuation_model() {
    let params: SpatialParams = SpatialParams::default();
    assert!(matches!(params.attenuation_model, AudioAttenuationMode::InverseSquared));
}

#[test]
fn audio_command_stop_voice_fields() {
    let cmd = AudioCommand::StopVoice {
        voice_id: AudioVoiceId::from_raw(1),
        fade: AudioFade::linear(0.2),
    };
    let AudioCommand::StopVoice { voice_id, fade } = cmd else {
        panic!("unexpected variant");
    };
    assert_eq!(voice_id, AudioVoiceId::from_raw(1));
    assert_eq!(fade, AudioFade::linear(0.2));
}

#[test]
fn audio_command_set_bus_volume_fields() {
    let cmd = AudioCommand::SetBusVolume {
        bus: AudioBusId::MASTER,
        volume: 0.8,
        fade: AudioFade::ease_out(0.05),
    };
    if let AudioCommand::SetBusVolume { bus, volume, fade } = cmd {
        assert_eq!(bus, AudioBusId::MASTER);
        assert!((volume - 0.8).abs() < f32::EPSILON);
        assert_eq!(fade, AudioFade::ease_out(0.05));
    } else {
        panic!("unexpected variant");
    }
}

#[test]
fn audio_command_set_master_volume_fields() {
    let cmd = AudioCommand::SetMasterVolume { volume: 0.5 };
    if let AudioCommand::SetMasterVolume { volume } = cmd {
        assert!((volume - 0.5).abs() < f32::EPSILON);
    } else {
        panic!("unexpected variant");
    }
}

#[test]
fn audio_command_set_speed_of_sound_fields() {
    let cmd = AudioCommand::SetSpeedOfSound { speed: 340.0 };
    if let AudioCommand::SetSpeedOfSound { speed } = cmd {
        assert!((speed - 340.0).abs() < f32::EPSILON);
    } else {
        panic!("unexpected variant");
    }
}

#[test]
fn audio_command_set_listener_state_fields() {
    let cmd = AudioCommand::SetListener {
        index: 0,
        listener: Some(
            acacia_audio_spatial::AudioListener::default()
                .with_position(Vector3::new(1.0, 2.0, 3.0))
                .with_forward(Vector3::new(0.0, 0.0, -1.0))
                .with_up(Vector3::UNIT_Y)
                .with_velocity(Vector3::ZERO),
        ),
    };
    if let AudioCommand::SetListener {
        index,
        listener: Some(listener),
    } = cmd
    {
        assert_eq!(index, 0);
        assert_eq!(listener.position, Vector3::new(1.0, 2.0, 3.0));
        assert_eq!(listener.forward, Vector3::new(0.0, 0.0, -1.0));
        assert_eq!(listener.up, Vector3::UNIT_Y);
        assert_eq!(listener.velocity, Vector3::ZERO);
    } else {
        panic!("unexpected variant");
    }
}

#[test]
fn audio_command_pause_resume_voice_fields() {
    let pause = AudioCommand::PauseVoice {
        voice_id: AudioVoiceId::from_raw(5),
    };
    let resume = AudioCommand::ResumeVoice {
        voice_id: AudioVoiceId::from_raw(5),
    };
    assert!(matches!(
        pause,
        AudioCommand::PauseVoice { voice_id } if voice_id == AudioVoiceId::from_raw(5)
    ));
    assert!(matches!(
        resume,
        AudioCommand::ResumeVoice { voice_id } if voice_id == AudioVoiceId::from_raw(5)
    ));
}

#[test]
fn audio_command_set_voice_playback_rate_fields() {
    let cmd = AudioCommand::SetVoicePlaybackRate {
        voice_id: AudioVoiceId::from_raw(3),
        playback_rate: 1.5,
    };
    if let AudioCommand::SetVoicePlaybackRate {
        voice_id,
        playback_rate,
    } = cmd
    {
        assert_eq!(voice_id, AudioVoiceId::from_raw(3));
        assert!((playback_rate - 1.5).abs() < f32::EPSILON);
    } else {
        panic!("unexpected variant");
    }
}
