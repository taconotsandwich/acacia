use acacia_app::{SettingsFieldDef, SettingsFieldType, SettingsSchema, SettingsScope, SettingsSection};

use crate::settings_fields::SettingsCategory;
use crate::state::EditorState;

const DEFAULT_AUTO_REFRESH: bool = true;

pub fn settings_category() -> SettingsCategory {
    let mut defaults = acacia_binary::Table::new();
    defaults.insert(
        "auto_refresh".into(),
        acacia_binary::Value::Boolean(DEFAULT_AUTO_REFRESH),
    );
    SettingsCategory::new(
        "editor",
        "Editor",
        SettingsSchema {
            sections: vec![SettingsSection {
                title: "Asset Pipeline".into(),
                fields: vec![SettingsFieldDef {
                    key: "auto_refresh".into(),
                    label: "Auto Refresh".into(),
                    field_type: SettingsFieldType::Bool,
                    tooltip: Some("Build project scripts automatically after source files are saved.".into()),
                    range: None,
                    variants: None,
                }],
            }],
        },
    )
    .with_scope(SettingsScope::User)
    .with_defaults(defaults)
}

pub(crate) fn auto_refresh(state: &EditorState) -> bool {
    state
        .settings_file(SettingsScope::User, "editor")
        .and_then(|file| std::fs::read(file).ok())
        .and_then(|bytes| acacia_app::decode_authored_settings_table(&bytes).ok())
        .and_then(|table| table.get("auto_refresh").and_then(acacia_binary::Value::as_bool))
        .unwrap_or(DEFAULT_AUTO_REFRESH)
}
