use acacia_app::{AuthoringSettingsProvider, SettingsSchema, SettingsScope};

pub struct ProjectSettingsMetadata {
    pub key: &'static str,
    pub label: &'static str,
    pub scope: SettingsScope,
    pub schema: SettingsSchema,
    pub defaults: acacia_binary::Table,
    pub type_name: Option<&'static str>,
}

impl ProjectSettingsMetadata {
    fn provider<T: AuthoringSettingsProvider>() -> Self {
        let defaults = T::default()
            .to_value_table()
            .unwrap_or_else(|err| panic!("default settings for '{}' failed to encode: {err}", T::KEY));
        Self {
            key: T::KEY,
            label: T::DISPLAY_NAME,
            scope: T::SCOPE,
            schema: T::schema(),
            defaults,
            type_name: None,
        }
    }
}

pub fn project_settings_metadata() -> Vec<ProjectSettingsMetadata> {
    #[allow(unused_mut)]
    let mut categories = vec![
        ProjectSettingsMetadata::provider::<acacia_app::PlayerSettings>(),
        #[cfg(feature = "editor-package-acacia-rendering")]
        ProjectSettingsMetadata {
            type_name: Some(acacia_render::AcaciaRenderPipelineAsset::ASSET_TYPE),
            ..ProjectSettingsMetadata::provider::<acacia_render::AcaciaRenderPipelineAsset>()
        },
        #[cfg(feature = "editor-package-acacia-rendering")]
        ProjectSettingsMetadata {
            type_name: Some(acacia_render::engine::SORT_LAYER_SETTINGS_ASSET_TYPE),
            ..ProjectSettingsMetadata::provider::<acacia_render::SortLayerSettings>()
        },
        ProjectSettingsMetadata::provider::<acacia_app::RenderLayerSettings>(),
        ProjectSettingsMetadata::provider::<acacia_app::CollisionSettings>(),
        ProjectSettingsMetadata::provider::<acacia_app::TagSettings>(),
        ProjectSettingsMetadata::provider::<acacia_app::ZoneLayerSettings>(),
    ];
    #[cfg(feature = "editor-package-acacia-physics3d")]
    categories.push(ProjectSettingsMetadata::provider::<acacia_physics3d::PhysicsSettings3D>());
    #[cfg(feature = "editor-package-acacia-physics2d")]
    categories.push(ProjectSettingsMetadata::provider::<acacia_physics2d::PhysicsSettings2D>());
    #[cfg(feature = "editor-package-acacia-audio")]
    categories.push(ProjectSettingsMetadata::provider::<acacia_audio::AudioMixerSettings>());
    #[cfg(all(feature = "editor-package-acacia-input", feature = "input-authoring"))]
    categories.push(ProjectSettingsMetadata::provider::<acacia_input::InputSettings>());
    #[cfg(any(
        feature = "editor-package-acacia-navigation2d",
        feature = "editor-package-acacia-navigation3d"
    ))]
    categories.push(ProjectSettingsMetadata::provider::<
        acacia_navigation::settings::NavigationSettings,
    >());
    categories
}

#[cfg(test)]
#[path = "tests/settings.rs"]
mod tests;
