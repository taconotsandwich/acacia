use super::*;

#[test]
fn default_skybox_is_disabled() {
    let skybox = Skybox::default();
    assert!(!skybox.enabled);
    assert_eq!(skybox.intensity, 1.0);
    assert_eq!(skybox.cubemap, TextureHandle::PLACEHOLDER);
}

#[test]
fn skybox_can_be_enabled() {
    let skybox = Skybox {
        enabled: true,
        intensity: 2.0,
        ..Default::default()
    };
    assert!(skybox.enabled);
    assert_eq!(skybox.intensity, 2.0);
}
