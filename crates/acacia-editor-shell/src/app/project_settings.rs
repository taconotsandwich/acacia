use acacia_editor::settings_fields::SettingsCategory;

/// The project-settings categories the Project Settings inspector renders, one
/// per settings provider the shell links. editor-core stays decoupled from the
/// provider crates and is handed this concrete `(key, label, schema)` list at
/// construction; each entry's `key`/`label` come from the provider's
/// `SettingsProvider::KEY` and `AuthoringSettingsProvider` metadata describe
/// the editable fields.
///
/// Each provider crate is a shell dependency so its `(key, label, schema)` can
/// be injected here; `acacia-input` (`InputSettings`) and `acacia-navigation-core`
/// (`NavigationConfig`) are linked solely for their settings categories. Order:
/// Player first (the most-edited category), then the rest roughly by domain.
///
/// Terrain is deliberately absent: no crate implements `SettingsProvider` for a
/// terrain category (`acacia-terrain` exposes per-node authoring, not a
/// project-wide `settings/project/terrain.acaciadata`), so there is nothing to
/// inject -- adding `acacia-terrain` as a dependency here would render no fields.
/// A terrain section requires a `TerrainConfig: SettingsProvider` to exist first;
/// only then does linking its crate become worthwhile.
///
/// `NavigationConfig` uses the empty authoring schema, so its category currently
/// renders no editable fields. It is still injected so the editor and runtime
/// register the same set of providers.
pub(super) fn project_settings_categories() -> Vec<SettingsCategory> {
    use acacia_app::{AuthoringSettingsProvider as _, SettingsProvider as _};
    #[allow(unused_mut)]
    let mut categories = vec![
        SettingsCategory::new(
            acacia_app::PlayerConfig::KEY,
            acacia_app::PlayerConfig::DISPLAY_NAME,
            acacia_app::PlayerConfig::schema(),
        )
        .with_scope(acacia_app::PlayerConfig::SCOPE),
        #[cfg(feature = "editor-package-acacia-rendering")]
        SettingsCategory::new(
            acacia_render::RenderPipelineSettings::KEY,
            acacia_render::RenderPipelineSettings::DISPLAY_NAME,
            acacia_render::RenderPipelineSettings::schema(),
        )
        .with_type_name(acacia_render::RenderPipelineSettings::ASSET_TYPE),
        SettingsCategory::new(
            acacia_app::LayerSettings::KEY,
            acacia_app::LayerSettings::DISPLAY_NAME,
            acacia_app::LayerSettings::schema(),
        ),
    ];
    #[cfg(feature = "editor-package-acacia-physics3d")]
    categories.push(SettingsCategory::new(
        acacia_physics3d::PhysicsConfig3D::KEY,
        acacia_physics3d::PhysicsConfig3D::DISPLAY_NAME,
        acacia_physics3d::PhysicsConfig3D::schema(),
    ));
    #[cfg(feature = "editor-package-acacia-physics2d")]
    categories.push(SettingsCategory::new(
        acacia_physics2d::PhysicsConfig2D::KEY,
        acacia_physics2d::PhysicsConfig2D::DISPLAY_NAME,
        acacia_physics2d::PhysicsConfig2D::schema(),
    ));
    #[cfg(feature = "editor-package-acacia-audio")]
    categories.push(SettingsCategory::new(
        acacia_audio::AudioConfig::KEY,
        acacia_audio::AudioConfig::DISPLAY_NAME,
        acacia_audio::AudioConfig::schema(),
    ));
    #[cfg(feature = "editor-package-acacia-input")]
    categories.push(SettingsCategory::new(
        acacia_input::InputSettings::KEY,
        acacia_input::InputSettings::DISPLAY_NAME,
        acacia_input::InputSettings::schema(),
    ));
    #[cfg(any(
        feature = "editor-package-acacia-navigation2d",
        feature = "editor-package-acacia-navigation3d"
    ))]
    categories.push(SettingsCategory::new(
        acacia_navigation_core::NavigationConfig::KEY,
        acacia_navigation_core::NavigationConfig::DISPLAY_NAME,
        acacia_navigation_core::NavigationConfig::schema(),
    ));
    categories
}
