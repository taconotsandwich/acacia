use super::*;
use acacia_ecs::Component;

#[test]
fn listener_default_volume_is_one() {
    let r = AudioListener3D::default();
    assert_eq!(r.volume, 1.0);
}

#[test]
fn audio_listener_3d_name() {
    assert_eq!(AudioListener3D::name(), "AudioListener3D");
}

#[test]
fn audio_listener_2d_name() {
    assert_eq!(AudioListener2D::name(), "AudioListener2D");
}
