use super::*;
use acacia_ecs::Component;

#[test]
fn component_default_has_no_instances() {
    let e = AudioSource3D::default();
    assert!(e.instances.is_empty());
}

#[test]
fn component_default_has_playback_properties() {
    let e = AudioSource3D::default();
    assert!(e.sound_id.is_none());
    assert!(e.sound.is_none());
    assert_eq!(e.bus, BusId(0));
    assert_eq!(e.volume, 1.0);
    assert_eq!(e.playback_rate, 1.0);
    assert_eq!(e.pan, 0.0);
    assert_eq!(e.min_distance, 1.0);
    assert_eq!(e.max_distance, 100.0);
    assert!(matches!(
        e.attenuation_model,
        AttenuationModel::InverseSquared
    ));
    assert!(!e.loop_enabled);
}

#[test]
fn component_spatial_params_use_stored_properties() {
    let e = AudioSource3D {
        settings: AudioSourceSettings {
            min_distance: 2.0,
            max_distance: 30.0,
            attenuation_model: AttenuationModel::Logarithmic,
            ..AudioSourceSettings::default()
        },
    };
    let spatial = e
        .spatial_params_at(
            Vec3::new(1.0, 2.0, 3.0),
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
    assert_eq!(spatial.position, Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(spatial.min_distance, 2.0);
    assert_eq!(spatial.max_distance, 30.0);
    assert!(matches!(
        *spatial.attenuation_model,
        AttenuationModel::Logarithmic
    ));
}

#[test]
fn component_spatial_params_with_velocity_carries_velocity() {
    let e = AudioSource3D::default();
    let spatial = e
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
fn listener_default_volume_is_one() {
    let r = AudioListener3D::default();
    assert_eq!(r.volume, 1.0);
}

#[test]
fn component_clone() {
    let mut e = AudioSource3D::default();
    e.instances.push(VoiceId(1));
    e.instances.push(VoiceId(2));
    let e2 = e.clone();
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
fn audio_listener_3d_name() {
    assert_eq!(AudioListener3D::name(), "AudioListener3D");
}

#[test]
fn audio_listener_2d_name() {
    assert_eq!(AudioListener2D::name(), "AudioListener2D");
}
