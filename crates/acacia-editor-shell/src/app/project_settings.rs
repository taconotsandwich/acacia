use acacia_editor::settings_fields::SettingsCategory;

/// The project-settings categories the Project Settings inspector renders, one
/// per settings provider the shell links. editor-core stays decoupled from the
/// provider crates and is handed this concrete `(key, label, schema)` list at
/// construction; each entry's `key`/`label` come from the provider's
/// `SettingsProvider::KEY`/`DISPLAY_NAME` and its `schema()` describes the
/// editable fields.
///
/// Each provider crate is a shell dependency so its `(key, label, schema)` can
/// be injected here; `acacia-input` (`InputSettings`) and `acacia-navigation`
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
/// `NavigationConfig` does not override `SettingsProvider::schema()` (it returns
/// the empty default), so its category currently renders no editable fields --
/// the same situation as `Physics2DConfig`. It is still injected so the editor
/// and runtime register the same set of providers; the section gains fields once
/// the provider supplies a schema.
pub(super) fn project_settings_categories() -> Vec<SettingsCategory> {
    use acacia_app::SettingsProvider as _;
    #[allow(unused_mut)]
    let mut categories = vec![
        SettingsCategory::new(
            acacia_app::PlayerConfig::KEY,
            acacia_app::PlayerConfig::DISPLAY_NAME,
            acacia_app::PlayerConfig::schema(),
        )
        .with_scope(acacia_app::PlayerConfig::SCOPE),
        #[cfg(feature = "editor-package-acacia-render")]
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
        acacia_physics3d::Physics3DConfig::KEY,
        acacia_physics3d::Physics3DConfig::DISPLAY_NAME,
        acacia_physics3d::Physics3DConfig::schema(),
    ));
    #[cfg(feature = "editor-package-acacia-physics2d")]
    categories.push(SettingsCategory::new(
        acacia_physics2d::Physics2DConfig::KEY,
        acacia_physics2d::Physics2DConfig::DISPLAY_NAME,
        acacia_physics2d::Physics2DConfig::schema(),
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
        acacia_navigation::NavigationConfig::KEY,
        acacia_navigation::NavigationConfig::DISPLAY_NAME,
        acacia_navigation::NavigationConfig::schema(),
    ));
    categories
}
