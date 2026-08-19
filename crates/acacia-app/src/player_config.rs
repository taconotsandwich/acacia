#[cfg(any(feature = "authoring", test))]
use acacia_binary::to_value;
use acacia_binary::{from_value, Table, Value};
use serde::Deserialize;
#[cfg(any(feature = "authoring", test))]
use serde::Serialize;

use acacia_ecs::Resource;

#[cfg(any(feature = "authoring", test))]
use crate::settings::{
    AuthoringSettingsProvider, SettingsFieldDef, SettingsFieldType, SettingsRange, SettingsSchema,
    SettingsSection,
};
use crate::settings::{SettingsError, SettingsProvider};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(rename_all = "lowercase")]
pub enum FullscreenMode {
    Windowed,
    Borderless,
    Exclusive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(rename_all = "lowercase")]
pub enum ColorSpace {
    Linear,
    Gamma,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(rename_all = "lowercase")]
pub enum CursorLockMode {
    None,
    Locked,
    Confined,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(rename_all = "snake_case")]
pub enum WebCanvasResizePolicy {
    Browser,
    Project,
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(rename_all = "snake_case")]
pub enum WebRenderScaleMode {
    DevicePixelRatio,
    Fixed,
    Capped,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(default)]
pub struct PlayerConfig {
    pub default_width: u32,
    pub default_height: u32,
    pub fullscreen_mode: FullscreenMode,
    pub resizable: bool,
    pub transparent: bool,
    pub decorations: bool,
    pub click_through: bool,
    pub fit_primary_monitor: bool,
    pub always_on_top: bool,
    pub vsync: bool,
    pub target_frame_rate: i32,
    pub run_in_background: bool,
    pub color_space: ColorSpace,
    pub default_cursor_visible: bool,
    pub default_cursor_lock_mode: CursorLockMode,
    pub web_canvas_resize_policy: WebCanvasResizePolicy,
    pub web_render_scale_mode: WebRenderScaleMode,
    pub web_fixed_render_scale: f64,
    pub web_max_render_scale: f64,
}

impl Default for PlayerConfig {
    fn default() -> Self {
        Self {
            default_width: 1920,
            default_height: 1080,
            fullscreen_mode: FullscreenMode::Windowed,
            resizable: true,
            transparent: false,
            decorations: true,
            click_through: false,
            fit_primary_monitor: false,
            always_on_top: false,
            vsync: true,
            target_frame_rate: -1,
            run_in_background: true,
            color_space: ColorSpace::Linear,
            default_cursor_visible: true,
            default_cursor_lock_mode: CursorLockMode::None,
            web_canvas_resize_policy: WebCanvasResizePolicy::Browser,
            web_render_scale_mode: WebRenderScaleMode::DevicePixelRatio,
            web_fixed_render_scale: 1.0,
            web_max_render_scale: 2.0,
        }
    }
}

impl Resource for PlayerConfig {}

impl SettingsProvider for PlayerConfig {
    const KEY: &'static str = "player";
    const SCOPE: crate::SettingsScope = crate::SettingsScope::Player;

    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        let config: Self = from_value(Value::Table(table.clone()))?;
        config.validate_web_scaling()
    }
}

#[cfg(any(feature = "authoring", test))]
impl AuthoringSettingsProvider for PlayerConfig {
    const DISPLAY_NAME: &'static str = "Player";

    fn to_value_table(&self) -> Result<Table, SettingsError> {
        let value = to_value(self)?;
        match value {
            Value::Table(table) => Ok(table),
            _ => unreachable!("PlayerConfig serializes to a value table"),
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
                        SettingsFieldDef {
                            key: "transparent".to_string(),
                            label: "Transparent".to_string(),
                            field_type: SettingsFieldType::Bool,
                            tooltip: Some("Composite the window over the desktop".to_string()),
                            range: None,
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "decorations".to_string(),
                            label: "Decorations".to_string(),
                            field_type: SettingsFieldType::Bool,
                            tooltip: Some("Show the operating-system window frame".to_string()),
                            range: None,
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "click_through".to_string(),
                            label: "Click Through".to_string(),
                            field_type: SettingsFieldType::Bool,
                            tooltip: Some("Pass pointer input through the window".to_string()),
                            range: None,
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "fit_primary_monitor".to_string(),
                            label: "Fit Primary Monitor".to_string(),
                            field_type: SettingsFieldType::Bool,
                            tooltip: Some("Cover the primary monitor without entering fullscreen".to_string()),
                            range: None,
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "always_on_top".to_string(),
                            label: "Always On Top".to_string(),
                            field_type: SettingsFieldType::Bool,
                            tooltip: Some("Keep the window above normal application windows".to_string()),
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
                            tooltip: Some(
                                "Positive target frame rate; non-positive values follow VSync when enabled or run uncapped when disabled"
                                    .to_string(),
                            ),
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
                SettingsSection {
                    title: "Web".to_string(),
                    fields: vec![
                        SettingsFieldDef {
                            key: "web_canvas_resize_policy".to_string(),
                            label: "Canvas Resize Policy".to_string(),
                            field_type: SettingsFieldType::Enum,
                            tooltip: Some(
                                "How the web target sizes the canvas element".to_string(),
                            ),
                            range: None,
                            variants: Some(vec![
                                "browser".to_string(),
                                "project".to_string(),
                                "manual".to_string(),
                            ]),
                        },
                        SettingsFieldDef {
                            key: "web_render_scale_mode".to_string(),
                            label: "Render Scale Mode".to_string(),
                            field_type: SettingsFieldType::Enum,
                            tooltip: Some(
                                "How the web target chooses canvas backing resolution".to_string(),
                            ),
                            range: None,
                            variants: Some(vec![
                                "device_pixel_ratio".to_string(),
                                "fixed".to_string(),
                                "capped".to_string(),
                            ]),
                        },
                        SettingsFieldDef {
                            key: "web_fixed_render_scale".to_string(),
                            label: "Fixed Render Scale".to_string(),
                            field_type: SettingsFieldType::Float,
                            tooltip: Some(
                                "Backing-pixel scale when Render Scale Mode is Fixed".to_string(),
                            ),
                            range: Some(SettingsRange {
                                min: 0.25,
                                max: 4.0,
                            }),
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "web_max_render_scale".to_string(),
                            label: "Max Render Scale".to_string(),
                            field_type: SettingsFieldType::Float,
                            tooltip: Some(
                                "Maximum backing-pixel scale when Render Scale Mode is Capped"
                                    .to_string(),
                            ),
                            range: Some(SettingsRange {
                                min: 0.25,
                                max: 4.0,
                            }),
                            variants: None,
                        },
                    ],
                },
            ],
        }
    }
}

impl PlayerConfig {
    fn validate_web_scaling(self) -> Result<Self, SettingsError> {
        if !self.web_fixed_render_scale.is_finite() || self.web_fixed_render_scale <= 0.0 {
            return Err(SettingsError::InvalidValue {
                field: "web_fixed_render_scale".to_string(),
                message: "must be a positive finite number".to_string(),
            });
        }
        if !self.web_max_render_scale.is_finite() || self.web_max_render_scale <= 0.0 {
            return Err(SettingsError::InvalidValue {
                field: "web_max_render_scale".to_string(),
                message: "must be a positive finite number".to_string(),
            });
        }
        Ok(self)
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
        assert!(!config.transparent);
        assert!(config.decorations);
        assert!(!config.click_through);
        assert!(!config.fit_primary_monitor);
        assert!(!config.always_on_top);
        assert!(config.vsync);
        assert_eq!(config.target_frame_rate, -1);
        assert!(config.run_in_background);
        assert_eq!(config.color_space, ColorSpace::Linear);
        assert!(config.default_cursor_visible);
        assert_eq!(config.default_cursor_lock_mode, CursorLockMode::None);
        assert_eq!(
            config.web_canvas_resize_policy,
            WebCanvasResizePolicy::Browser
        );
        assert_eq!(
            config.web_render_scale_mode,
            WebRenderScaleMode::DevicePixelRatio
        );
        assert_eq!(config.web_fixed_render_scale, 1.0);
        assert_eq!(config.web_max_render_scale, 2.0);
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
    fn settings_provider_to_value_table() {
        let config = PlayerConfig::default();
        let table = config.to_value_table().unwrap();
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
        assert_eq!(
            table.get("web_canvas_resize_policy").unwrap().as_str(),
            Some("browser")
        );
        assert_eq!(
            table.get("web_render_scale_mode").unwrap().as_str(),
            Some("device_pixel_ratio")
        );
    }

    #[test]
    fn settings_provider_from_value_table_full() {
        let config = PlayerConfig {
            default_width: 2560,
            default_height: 1440,
            fullscreen_mode: FullscreenMode::Exclusive,
            resizable: false,
            transparent: true,
            decorations: false,
            click_through: true,
            fit_primary_monitor: true,
            always_on_top: true,
            vsync: false,
            target_frame_rate: 60,
            run_in_background: false,
            color_space: ColorSpace::Gamma,
            default_cursor_visible: false,
            default_cursor_lock_mode: CursorLockMode::Confined,
            web_canvas_resize_policy: WebCanvasResizePolicy::Project,
            web_render_scale_mode: WebRenderScaleMode::Capped,
            web_fixed_render_scale: 1.5,
            web_max_render_scale: 1.75,
        };
        let table = config.to_value_table().unwrap();
        let restored = PlayerConfig::from_value_table(&table).unwrap();
        assert_eq!(config, restored);
    }

    #[test]
    fn settings_provider_from_value_table_partial() {
        let mut table = Table::new();
        table.insert("default_width".to_string(), Value::Integer(800));
        table.insert("vsync".to_string(), Value::Boolean(false));

        let config = PlayerConfig::from_value_table(&table).unwrap();
        // Overridden values
        assert_eq!(config.default_width, 800);
        assert!(!config.vsync);
        // Default values preserved
        assert_eq!(config.default_height, 1080);
        assert_eq!(config.fullscreen_mode, FullscreenMode::Windowed);
        assert!(config.resizable);
        assert_eq!(config.target_frame_rate, -1);
        assert_eq!(
            config.web_canvas_resize_policy,
            WebCanvasResizePolicy::Browser
        );
    }

    #[test]
    fn settings_provider_from_value_table_empty() {
        let table = Table::new();
        let config = PlayerConfig::from_value_table(&table).unwrap();
        assert_eq!(config, PlayerConfig::default());
    }

    #[test]
    fn settings_provider_round_trip() {
        let config = PlayerConfig {
            default_width: 3840,
            default_height: 2160,
            fullscreen_mode: FullscreenMode::Borderless,
            resizable: false,
            transparent: true,
            decorations: false,
            click_through: true,
            fit_primary_monitor: true,
            always_on_top: true,
            vsync: true,
            target_frame_rate: 144,
            run_in_background: false,
            color_space: ColorSpace::Gamma,
            default_cursor_visible: false,
            default_cursor_lock_mode: CursorLockMode::Locked,
            web_canvas_resize_policy: WebCanvasResizePolicy::Manual,
            web_render_scale_mode: WebRenderScaleMode::Fixed,
            web_fixed_render_scale: 2.0,
            web_max_render_scale: 3.0,
        };
        let table = config.to_value_table().unwrap();
        let restored = PlayerConfig::from_value_table(&table).unwrap();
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
            web_canvas_resize_policy: WebCanvasResizePolicy::Project,
            web_render_scale_mode: WebRenderScaleMode::DevicePixelRatio,
            ..Default::default()
        };
        let serialized = toml::to_string(&config).unwrap();
        assert!(serialized.contains("\"borderless\""));
        assert!(serialized.contains("\"gamma\""));
        assert!(serialized.contains("\"locked\""));
        assert!(serialized.contains("\"project\""));
        assert!(serialized.contains("\"device_pixel_ratio\""));
    }
}
