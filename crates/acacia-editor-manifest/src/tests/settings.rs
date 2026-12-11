use acacia_app::{AuthoringSettingsProvider, PlayerConfig, RenderLayerSettings};

use super::project_settings_metadata;

#[test]
fn project_settings_metadata_carries_provider_defaults() {
    let categories = project_settings_metadata();

    let player = categories
        .iter()
        .find(|category| category.key == "player")
        .expect("player settings metadata");
    assert_eq!(player.defaults, PlayerConfig::default().to_value_table().unwrap());
    assert!(!player.defaults.is_empty());

    let render_layers = categories
        .iter()
        .find(|category| category.key == "render_layers")
        .expect("render_layers settings metadata");
    assert_eq!(
        render_layers.defaults,
        RenderLayerSettings::default().to_value_table().unwrap()
    );
    assert!(!render_layers.defaults.is_empty());
}
