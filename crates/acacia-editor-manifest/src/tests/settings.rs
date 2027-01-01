use acacia_app::{AuthoringSettingsProvider, PlayerSettings, RenderLayerSettings};

use super::project_settings_metadata;

#[cfg(feature = "editor-package-acacia-input")]
#[test]
fn input_settings_metadata_follows_input_authoring() {
    let metadata = project_settings_metadata();
    let category = metadata.iter().find(|category| category.key == "input");

    #[cfg(feature = "input-authoring")]
    assert_eq!(
        category.expect("input settings category").defaults,
        acacia_input::InputSettings::default().to_value_table().unwrap()
    );
    #[cfg(not(feature = "input-authoring"))]
    assert!(category.is_none());
}

#[test]
fn project_settings_metadata_carries_provider_defaults() {
    let categories = project_settings_metadata();

    let player = categories
        .iter()
        .find(|category| category.key == "player")
        .expect("player settings metadata");
    assert_eq!(player.defaults, PlayerSettings::default().to_value_table().unwrap());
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

#[test]
fn project_settings_metadata_names_the_class_that_reads_each_category() {
    let categories = project_settings_metadata();
    for (key, type_name) in [
        ("player", Some("acacia.app.playersettings")),
        ("render_layers", Some("acacia.app.renderlayersettings")),
        ("zone_layers", None),
        ("testing", None),
    ] {
        let category = categories
            .iter()
            .find(|category| category.key == key)
            .unwrap_or_else(|| panic!("{key} settings metadata"));
        assert_eq!(category.type_name, type_name, "{key}");
    }
}
