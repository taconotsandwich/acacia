use acacia_app::{AuthoringSettingsProvider, SettingsSchema, SettingsScope};

pub struct ProjectSettingsMetadata {
    pub key: &'static str,
    pub label: &'static str,
    pub scope: SettingsScope,
    pub schema: SettingsSchema,
    pub type_name: Option<&'static str>,
}

impl ProjectSettingsMetadata {
    fn provider<T: AuthoringSettingsProvider>() -> Self {
        Self {
            key: T::KEY,
            label: T::DISPLAY_NAME,
            scope: T::SCOPE,
            schema: T::schema(),
            type_name: None,
        }
    }
}

pub fn project_settings_metadata() -> Vec<ProjectSettingsMetadata> {
    #[allow(unused_mut)]
    let mut categories = vec![
        ProjectSettingsMetadata::provider::<acacia_app::PlayerConfig>(),
        #[cfg(feature = "editor-package-acacia-rendering")]
        ProjectSettingsMetadata {
            type_name: Some(acacia_render::RenderPipelineSettings::ASSET_TYPE),
            ..ProjectSettingsMetadata::provider::<acacia_render::RenderPipelineSettings>()
        },
        #[cfg(feature = "editor-package-acacia-rendering")]
        ProjectSettingsMetadata {
            type_name: Some(acacia_render::SortLayerSettings::ASSET_TYPE),
            ..ProjectSettingsMetadata::provider::<acacia_render::SortLayerSettings>()
        },
        ProjectSettingsMetadata::provider::<acacia_app::RenderLayerSettings>(),
        ProjectSettingsMetadata::provider::<acacia_app::CollisionSettings>(),
        ProjectSettingsMetadata::provider::<acacia_app::TagSettings>(),
        ProjectSettingsMetadata::provider::<acacia_app::ZoneLayerSettings>(),
    ];
    #[cfg(feature = "editor-package-acacia-physics3d")]
    categories.push(ProjectSettingsMetadata::provider::<acacia_physics3d::PhysicsConfig3D>());
    #[cfg(feature = "editor-package-acacia-physics2d")]
    categories.push(ProjectSettingsMetadata::provider::<acacia_physics2d::PhysicsConfig2D>());
    #[cfg(feature = "editor-package-acacia-audio")]
    categories.push(ProjectSettingsMetadata::provider::<acacia_audio::AudioConfig>());
    #[cfg(feature = "editor-package-acacia-input")]
    categories.push(ProjectSettingsMetadata::provider::<acacia_input::InputSettings>());
    #[cfg(any(
        feature = "editor-package-acacia-navigation2d",
        feature = "editor-package-acacia-navigation3d"
    ))]
    categories.push(ProjectSettingsMetadata::provider::<
        acacia_navigation::config::NavigationConfig,
    >());
    categories
}
