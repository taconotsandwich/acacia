use serde::{Deserialize, Serialize};

use acacia_ecs::Resource;

use crate::settings::{
    SettingsError, SettingsFieldDef, SettingsFieldType, SettingsProvider, SettingsSchema,
    SettingsSection,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FullscreenMode {
    Windowed,
    Borderless,
    Exclusive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColorSpace {
    Linear,
    Gamma,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CursorLockMode {
    None,
    Locked,
    Confined,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlayerConfig {
    pub default_width: u32,
    pub default_height: u32,
    pub fullscreen_mode: FullscreenMode,
    pub resizable: bool,
    pub vsync: bool,
    pub target_frame_rate: i32,
    pub run_in_background: bool,
    pub color_space: ColorSpace,
    pub default_cursor_visible: bool,
    pub default_cursor_lock_mode: CursorLockMode,
}

impl Default for PlayerConfig {
    fn default() -> Self {
        Self {
            default_width: 1920,
            default_height: 1080,
            fullscreen_mode: FullscreenMode::Windowed,
            resizable: true,
            vsync: true,
            target_frame_rate: -1,
            run_in_background: true,
            color_space: ColorSpace::Linear,
            default_cursor_visible: true,
            default_cursor_lock_mode: CursorLockMode::None,
        }
    }
}

impl Resource for PlayerConfig {}

impl SettingsProvider for PlayerConfig {
    const KEY: &'static str = "player";
    const DISPLAY_NAME: &'static str = "Player";

    fn from_toml_table(table: &toml::Table) -> Result<Self, SettingsError> {
        // Start from default, serialize it to a table, then overlay the input.
        let default_value = toml::Value::try_from(Self::default())?;
        let mut base = match default_value {
            toml::Value::Table(t) => t,
            _ => unreachable!("PlayerConfig serializes to a TOML table"),
        };

        // Merge input values over the defaults.
        for (k, v) in table {
            base.insert(k.clone(), v.clone());
        }

        let config: Self = base.try_into()?;
        Ok(config)
    }

    fn to_toml_table(&self) -> Result<toml::Table, SettingsError> {
        let value = toml::Value::try_from(self)?;
        match value {
            toml::Value::Table(t) => Ok(t),
            _ => unreachable!("PlayerConfig serializes to a TOML table"),
        }
    }

    fn schema() -> SettingsSchema {
        SettingsSchema {
            sections: vec![
                SettingsSection {
                    title: "Window".to_string(),
                    fields: vec![
                        SettingsFieldDef {
                            key: "default_width".to_string(),
                            label: "Default Width".to_string(),
                            field_type: SettingsFieldType::Int,
                            tooltip: Some("Default window width in pixels".to_string()),
                            range: None,
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "default_height".to_string(),
                            label: "Default Height".to_string(),
                            field_type: SettingsFieldType::Int,
                            tooltip: Some("Default window height in pixels".to_string()),
                            range: None,
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "fullscreen_mode".to_string(),
                            label: "Fullscreen Mode".to_string(),
                            field_type: SettingsFieldType::Enum,
                            tooltip: Some("Window display mode".to_string()),
                            range: None,
                            variants: Some(vec![
                                "windowed".to_string(),
                                "borderless".to_string(),
                                "exclusive".to_string(),
                            ]),
                        },
                        SettingsFieldDef {
                            key: "resizable".to_string(),
                            label: "Resizable".to_string(),
                            field_type: SettingsFieldType::Bool,
                            tooltip: Some("Allow window resizing".to_string()),
                            range: None,
                            variants: None,
                        },
                    ],
                },
                SettingsSection {
                    title: "Rendering".to_string(),
                    fields: vec![
                        SettingsFieldDef {
                            key: "vsync".to_string(),
                            label: "VSync".to_string(),
                            field_type: SettingsFieldType::Bool,
                            tooltip: Some(
                                "Synchronize rendering to display refresh rate".to_string(),
                            ),
                            range: None,
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "target_frame_rate".to_string(),
                            label: "Target Frame Rate".to_string(),
                            field_type: SettingsFieldType::Int,
                            tooltip: Some("Target frame rate (-1 for unlimited)".to_string()),
                            range: None,
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "color_space".to_string(),
                            label: "Color Space".to_string(),
                            field_type: SettingsFieldType::Enum,
                            tooltip: Some("Rendering color space".to_string()),
                            range: None,
                            variants: Some(vec!["linear".to_string(), "gamma".to_string()]),
                        },
                    ],
                },
                SettingsSection {
                    title: "Cursor".to_string(),
                    fields: vec![
                        SettingsFieldDef {
                            key: "default_cursor_visible".to_string(),
                            label: "Cursor Visible".to_string(),
                            field_type: SettingsFieldType::Bool,
                            tooltip: Some("Show the system cursor".to_string()),
                            range: None,
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "default_cursor_lock_mode".to_string(),
                            label: "Cursor Lock Mode".to_string(),
                            field_type: SettingsFieldType::Enum,
                            tooltip: Some("Cursor confinement mode".to_string()),
                            range: None,
                            variants: Some(vec![
                                "none".to_string(),
                                "locked".to_string(),
                                "confined".to_string(),
                            ]),
                        },
                        SettingsFieldDef {
                            key: "run_in_background".to_string(),
                            label: "Run in Background".to_string(),
                            field_type: SettingsFieldType::Bool,
                            tooltip: Some(
                                "Continue running when the window loses focus".to_string(),
                            ),
                            range: None,
                            variants: None,
                        },
                    ],
                },
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_values() {
        let config = PlayerConfig::default();
        assert_eq!(config.default_width, 1920);
        assert_eq!(config.default_height, 1080);
        assert_eq!(config.fullscreen_mode, FullscreenMode::Windowed);
        assert!(config.resizable);
        assert!(config.vsync);
        assert_eq!(config.target_frame_rate, -1);
        assert!(config.run_in_background);
        assert_eq!(config.color_space, ColorSpace::Linear);
        assert!(config.default_cursor_visible);
        assert_eq!(config.default_cursor_lock_mode, CursorLockMode::None);
    }

    #[test]
    fn toml_round_trip() {
        let config = PlayerConfig::default();
        let serialized = toml::to_string(&config).unwrap();
        let deserialized: PlayerConfig = toml::from_str(&serialized).unwrap();
        assert_eq!(config, deserialized);
    }

    #[test]
    fn settings_provider_key_and_name() {
        assert_eq!(PlayerConfig::KEY, "player");
        assert_eq!(PlayerConfig::DISPLAY_NAME, "Player");
    }

    #[test]
    fn settings_provider_to_toml_table() {
        let config = PlayerConfig::default();
        let table = config.to_toml_table().unwrap();
        assert_eq!(table.get("default_width").unwrap().as_integer(), Some(1920));
        assert_eq!(
            table.get("default_height").unwrap().as_integer(),
            Some(1080)
        );
        assert_eq!(table.get("vsync").unwrap().as_bool(), Some(true));
        assert_eq!(
            table.get("fullscreen_mode").unwrap().as_str(),
            Some("windowed")
        );
    }

    #[test]
    fn settings_provider_from_toml_table_full() {
        let config = PlayerConfig {
            default_width: 2560,
            default_height: 1440,
            fullscreen_mode: FullscreenMode::Exclusive,
            resizable: false,
            vsync: false,
            target_frame_rate: 60,
            run_in_background: false,
            color_space: ColorSpace::Gamma,
            default_cursor_visible: false,
            default_cursor_lock_mode: CursorLockMode::Confined,
        };
        let table = config.to_toml_table().unwrap();
        let restored = PlayerConfig::from_toml_table(&table).unwrap();
        assert_eq!(config, restored);
    }

    #[test]
    fn settings_provider_from_toml_table_partial() {
        let mut table = toml::Table::new();
        table.insert("default_width".to_string(), toml::Value::Integer(800));
        table.insert("vsync".to_string(), toml::Value::Boolean(false));

        let config = PlayerConfig::from_toml_table(&table).unwrap();
        // Overridden values
        assert_eq!(config.default_width, 800);
        assert!(!config.vsync);
        // Default values preserved
        assert_eq!(config.default_height, 1080);
        assert_eq!(config.fullscreen_mode, FullscreenMode::Windowed);
        assert!(config.resizable);
        assert_eq!(config.target_frame_rate, -1);
    }

    #[test]
    fn settings_provider_from_toml_table_empty() {
        let table = toml::Table::new();
        let config = PlayerConfig::from_toml_table(&table).unwrap();
        assert_eq!(config, PlayerConfig::default());
    }

    #[test]
    fn settings_provider_round_trip() {
        let config = PlayerConfig {
            default_width: 3840,
            default_height: 2160,
            fullscreen_mode: FullscreenMode::Borderless,
            resizable: false,
            vsync: true,
            target_frame_rate: 144,
            run_in_background: false,
            color_space: ColorSpace::Gamma,
            default_cursor_visible: false,
            default_cursor_lock_mode: CursorLockMode::Locked,
        };
        let table = config.to_toml_table().unwrap();
        let restored = PlayerConfig::from_toml_table(&table).unwrap();
        assert_eq!(config, restored);
    }

    #[test]
    fn settings_provider_has_no_companion() {
        assert!(!PlayerConfig::has_companion());
    }

    #[test]
    fn enum_serde_lowercase() {
        let config = PlayerConfig {
            fullscreen_mode: FullscreenMode::Borderless,
            color_space: ColorSpace::Gamma,
            default_cursor_lock_mode: CursorLockMode::Locked,
            ..Default::default()
        };
        let serialized = toml::to_string(&config).unwrap();
        assert!(serialized.contains("\"borderless\""));
        assert!(serialized.contains("\"gamma\""));
        assert!(serialized.contains("\"locked\""));
    }
}
