use super::*;

#[test]
fn spatial_params_default_position_is_zero() {
    let params = SpatialParams::default();
    assert_eq!(params.position, Vec3::ZERO);
}

#[test]
fn spatial_params_default_velocity_is_zero() {
    let params = SpatialParams::default();
    assert_eq!(params.velocity, Vec3::ZERO);
}

#[test]
fn spatial_params_default_min_distance_is_one() {
    let params = SpatialParams::default();
    assert!((params.min_distance - 1.0).abs() < f32::EPSILON);
}

#[test]
fn spatial_params_default_max_distance_is_100() {
    let params = SpatialParams::default();
    assert!((params.max_distance - 100.0).abs() < f32::EPSILON);
}

#[test]
fn spatial_params_default_attenuation_model() {
    let params = SpatialParams::default();
    assert!(matches!(
        params.attenuation_model,
        AttenuationModel::InverseSquared
    ));
}

#[test]
fn audio_command_stop_voice_clone() {
    let cmd = AudioCommand::StopVoice {
        voice_id: VoiceId(1),
        fade_ms: 200,
    };
    let cloned = cmd.clone();
    assert!(matches!(
        cloned,
        AudioCommand::StopVoice {
            voice_id: VoiceId(1),
            fade_ms: 200
        }
    ));
}

#[test]
fn audio_command_set_bus_volume_clone() {
    let cmd = AudioCommand::SetBusVolume {
        bus_id: BusId(0),
        volume: 0.8,
        fade_ms: 50,
    };
    let cloned = cmd.clone();
    if let AudioCommand::SetBusVolume {
        bus_id,
        volume,
        fade_ms,
    } = cloned
    {
        assert_eq!(bus_id, BusId(0));
        assert!((volume - 0.8).abs() < f32::EPSILON);
        assert_eq!(fade_ms, 50);
    } else {
        panic!("unexpected variant");
    }
}

#[test]
fn audio_command_set_master_volume_clone() {
    let cmd = AudioCommand::SetMasterVolume { volume: 0.5 };
    let cloned = cmd.clone();
    if let AudioCommand::SetMasterVolume { volume } = cloned {
        assert!((volume - 0.5).abs() < f32::EPSILON);
    } else {
        panic!("unexpected variant");
    }
}

#[test]
fn audio_command_set_speed_of_sound_clone() {
    let cmd = AudioCommand::SetSpeedOfSound { speed: 340.0 };
    let cloned = cmd.clone();
    if let AudioCommand::SetSpeedOfSound { speed } = cloned {
        assert!((speed - 340.0).abs() < f32::EPSILON);
    } else {
        panic!("unexpected variant");
    }
}

#[test]
fn audio_command_set_listener_state_clone() {
    let cmd = AudioCommand::SetListenerState {
        position: Vec3::new(1.0, 2.0, 3.0),
        forward: Vec3::new(0.0, 0.0, -1.0),
        up: Vec3::Y,
        velocity: Vec3::ZERO,
    };
    let cloned = cmd.clone();
    if let AudioCommand::SetListenerState {
        position,
        forward,
        up,
        velocity,
    } = cloned
    {
        assert_eq!(position, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(forward, Vec3::new(0.0, 0.0, -1.0));
        assert_eq!(up, Vec3::Y);
        assert_eq!(velocity, Vec3::ZERO);
    } else {
        panic!("unexpected variant");
    }
}

#[test]
fn audio_command_pause_resume_voice_clone() {
    let pause = AudioCommand::PauseVoice {
        voice_id: VoiceId(5),
    };
    let resume = AudioCommand::ResumeVoice {
        voice_id: VoiceId(5),
    };
    assert!(matches!(
        pause.clone(),
        AudioCommand::PauseVoice {
            voice_id: VoiceId(5)
        }
    ));
    assert!(matches!(
        resume.clone(),
        AudioCommand::ResumeVoice {
            voice_id: VoiceId(5)
        }
    ));
}

#[test]
fn audio_command_set_voice_pitch_clone() {
    let cmd = AudioCommand::SetVoicePitch {
        voice_id: VoiceId(3),
        pitch: 1.5,
    };
    let cloned = cmd.clone();
    if let AudioCommand::SetVoicePitch { voice_id, pitch } = cloned {
        assert_eq!(voice_id, VoiceId(3));
        assert!((pitch - 1.5).abs() < f32::EPSILON);
    } else {
        panic!("unexpected variant");
    }
}
