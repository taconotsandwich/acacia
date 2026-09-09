use acacia_editor::settings_fields::SettingsCategory;

pub(super) fn project_settings_categories() -> Vec<SettingsCategory> {
    acacia_editor_manifest::project_settings_metadata()
        .into_iter()
        .map(|metadata| SettingsCategory {
            scope: metadata.scope,
            key: metadata.key.into(),
            label: metadata.label.into(),
            schema: metadata.schema,
            type_name: metadata.type_name.map(str::to_owned),
        })
        .collect()
}
