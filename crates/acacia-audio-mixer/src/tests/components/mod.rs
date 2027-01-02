use super::*;
use acacia_audio_core::engine::RawId as _;
use acacia_ecs::Component;

#[test]
fn component_default_has_no_instances() {
    let e = AudioSource3D::default();
    assert!(e.settings.instances.is_empty());
}

#[test]
fn component_default_has_playback_properties() {
    let e = AudioSource3D::default();
    assert!(e.settings.sound_id.is_none());
    assert!(e.settings.sound.is_none());
    assert_eq!(e.settings.bus, AudioBusId::MASTER);
    assert_eq!(e.settings.volume, 1.0);
    assert_eq!(e.settings.playback_rate, 1.0);
    assert_eq!(e.settings.pan, 0.0);
    assert_eq!(e.settings.min_distance, 1.0);
    assert_eq!(e.settings.max_distance, 100.0);
    assert!(matches!(
        e.settings.attenuation_model,
        AudioAttenuationMode::InverseSquared
    ));
    assert!(!e.settings.looping);
}

#[test]
fn component_spatial_params_use_stored_properties() {
    let e = AudioSource3D::from(AudioSourceSettings {
        min_distance: 2.0,
        max_distance: 30.0,
        attenuation_model: AudioAttenuationMode::Logarithmic,
        ..AudioSourceSettings::default()
    });
    let spatial = e
        .settings
        .spatial_params_at(Vec3::new(1.0, 2.0, 3.0), &acacia_audio_core::AudioMemory::default())
        .unwrap();
    assert_eq!(spatial.position, Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(spatial.min_distance, 2.0);
    assert_eq!(spatial.max_distance, 30.0);
    assert!(matches!(*spatial.attenuation_model, AudioAttenuationMode::Logarithmic));
}

#[test]
fn component_spatial_params_with_velocity_carries_velocity() {
    let e = AudioSource3D::default();
    let spatial = e
        .settings
        .spatial_params_at_with_velocity(
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 2.0, 0.0),
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
    assert_eq!(spatial.position, Vec3::new(1.0, 0.0, 0.0));
    assert_eq!(spatial.velocity, Vec3::new(0.0, 2.0, 0.0));
}

#[test]
fn component_clone() {
    let mut e = AudioSource3D::default();
    e.settings.instances.push(AudioVoiceId::from_raw(1));
    e.settings.instances.push(AudioVoiceId::from_raw(2));
    let e2 = e.settings.clone();
    assert_eq!(e2.instances.len(), 2);
}

#[test]
fn audio_source_3d_name() {
    assert_eq!(AudioSource3D::name(), "AudioSource3D");
}

#[test]
fn audio_source_2d_name() {
    assert_eq!(AudioSource2D::name(), "AudioSource2D");
}

#[test]
fn a_source_keeps_what_a_voice_can_play_and_refuses_the_rest() {
    let mut e = AudioSource3D::default();
    e.set_volume(0.5).unwrap();
    e.set_playback_rate(1.5).unwrap();
    e.set_pan(-1.0).unwrap();
    e.set_occlusion(0.25).unwrap();
    e.set_obstruction(0.75).unwrap();
    e.set_looping(true);
    e.set_bus(AudioBusId::from_raw(3));
    let stretch = AudioTimeStretchOptions {
        tempo: 2.0,
        ..Default::default()
    };
    e.set_time_stretch(stretch).unwrap();
    let cone = AudioCone {
        inner_angle: 30.0_f32.to_radians(),
        outer_angle: 60.0_f32.to_radians(),
        ..Default::default()
    };
    e.set_cone(Some(cone)).unwrap();
    let falloff = AudioAttenuation {
        min_distance: 2.0,
        max_distance: 9.0,
        model: AudioAttenuationMode::Linear,
    };
    e.set_attenuation(falloff.clone()).unwrap();
    let listeners = AudioListenerSelection {
        mask: 5,
        ..Default::default()
    };
    e.set_listeners(listeners);

    for volume in [-0.1, f32::NAN, f32::INFINITY] {
        assert!(e.set_volume(volume).is_err());
    }
    for rate in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert!(e.set_playback_rate(rate).is_err());
    }
    for pan in [-1.1, 1.1, f32::NAN] {
        assert!(e.set_pan(pan).is_err());
    }
    assert!(e.set_occlusion(1.1).is_err());
    assert!(e.set_obstruction(-0.1).is_err());
    assert!(
        e.set_time_stretch(AudioTimeStretchOptions { tempo: 0.0, ..stretch })
            .is_err()
    );
    assert!(
        e.set_cone(Some(AudioCone {
            outer_gain: f32::NAN,
            ..cone
        }))
        .is_err()
    );
    assert!(
        e.set_attenuation(AudioAttenuation {
            max_distance: 2.0,
            ..falloff.clone()
        })
        .is_err()
    );

    assert_eq!((e.volume(), e.playback_rate(), e.pan()), (0.5, 1.5, -1.0));
    assert_eq!((e.occlusion(), e.obstruction()), (0.25, 0.75));
    assert_eq!((e.looping(), e.bus()), (true, AudioBusId::from_raw(3)));
    assert_eq!((e.time_stretch(), e.cone()), (stretch, Some(cone)));
    assert_eq!((e.attenuation(), e.listeners()), (falloff, listeners));
    assert!(!e.has_sound() && !e.is_playing());
    e.settings.instances.push(AudioVoiceId::from_raw(1));
    e.settings.sound = Some(Handle::new(AssetId::new()));
    assert!(e.has_sound() && e.is_playing());
    e.set_cone(None).unwrap();
    assert_eq!(e.cone(), None);
}
