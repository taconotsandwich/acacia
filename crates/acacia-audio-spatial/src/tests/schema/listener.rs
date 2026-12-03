use super::*;
use acacia_ecs::Component;

#[test]
fn listener_default_volume_and_zone_layers() {
    let listener3d = AudioListener3D::default();
    assert_eq!(listener3d.volume, 1.0);
    assert_eq!(listener3d.zone_layers, acacia_zone::ZoneLayerMask::ALL);

    let listener2d = AudioListener2D::default();
    assert_eq!(listener2d.volume, 1.0);
    assert_eq!(listener2d.zone_layers, acacia_zone::ZoneLayerMask::ALL);
}

#[test]
fn audio_listener_3d_name() {
    assert_eq!(AudioListener3D::name(), "AudioListener3D");
}

#[test]
fn audio_listener_2d_name() {
    assert_eq!(AudioListener2D::name(), "AudioListener2D");
}
