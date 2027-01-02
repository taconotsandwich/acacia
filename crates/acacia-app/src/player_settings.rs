use alloc::string::ToString;
#[cfg(any(feature = "authoring", test))]
use alloc::vec;

#[cfg(any(feature = "authoring", test))]
use acacia_binary::to_value;
use acacia_binary::{Table, Value, from_value};
use serde::Deserialize;
#[cfg(any(feature = "authoring", test))]
use serde::Serialize;

use acacia_ecs::Resource;

use crate::FrameDemand;
#[cfg(any(feature = "authoring", test))]
use crate::settings::{
    AuthoringSettingsProvider, SettingsFieldDef, SettingsFieldType, SettingsRange, SettingsSchema, SettingsSection,
};
use crate::settings::{PreparedSettingsApply, SettingsError, SettingsProvider};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum WindowMode {
    Windowed,
    Borderless,
    Exclusive,
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum ColorSpace {
    Linear,
    Gamma,
}

use acacia_core::CursorLockMode;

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

/// How a window hands its finished frames to the display.
///
/// A surface offers only some of these. When it lacks the mode asked for, the
/// renderer presents in the first mode it has from that mode's list:
///
/// - `Off`: `Off`, `Mailbox`, `Adaptive`, `On`.
/// - `On`: `On`, `Adaptive`.
/// - `Adaptive`: `Adaptive`, `On`.
/// - `Mailbox`: `Mailbox`, `Off`, `Adaptive`, `On`.
///
/// Every list holds `On`, which every surface presents. The window keeps
/// reporting the mode asked for, not the one its surface took.
#[repr(u8)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum PresentMode {
    /// Each frame shows as soon as it is ready, without waiting for the
    /// display's refresh: frames can tear, and the frame rate is not capped.
    Off = 1,
    /// Each frame waits for the display's next refresh: frames never tear,
    /// and the frame rate follows the refresh rate.
    #[default]
    On = 0,
    /// Frames wait for the refresh as with `On`, but one that misses its
    /// refresh shows at once, so a late frame tears rather than waits.
    Adaptive = 2,
    /// The newest finished frame shows at each refresh, replacing an older one
    /// still waiting: frames never tear, and the frame rate is not capped.
    Mailbox = 3,
}

impl PresentMode {
    pub(crate) const fn as_u8(self) -> u8 {
        self as u8
    }

    pub(crate) const fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::On),
            1 => Some(Self::Off),
            2 => Some(Self::Adaptive),
            3 => Some(Self::Mailbox),
            _ => None,
        }
    }
}

/// Controls when gameplay update phases execute.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum FrameUpdateMode {
    Continuous = 0,
    OnDemand = 1,
}

impl FrameUpdateMode {
    pub(crate) fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Continuous),
            1 => Some(Self::OnDemand),
            _ => None,
        }
    }
}

/// Controls when rendering phases execute and a frame is presented.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum FrameRenderMode {
    Continuous = 0,
    OnDemand = 1,
}

impl FrameRenderMode {
    pub(crate) fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Continuous),
            1 => Some(Self::OnDemand),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(default)]
pub struct PlayerSettings {
    pub default_width: u32,
    pub default_height: u32,
    pub fullscreen_mode: WindowMode,
    pub resizable: bool,
    pub transparent: bool,
    pub decorations: bool,
    pub click_through: bool,
    pub fit_primary_monitor: bool,
    pub always_on_top: bool,
    pub present_mode: PresentMode,
    pub target_frame_rate: i32,
    pub frame_update_mode: FrameUpdateMode,
    pub frame_render_mode: FrameRenderMode,
    pub run_in_background: bool,
    pub color_space: ColorSpace,
    pub default_cursor_visible: bool,
    pub default_cursor_lock_mode: CursorLockMode,
    pub web_canvas_resize_policy: WebCanvasResizePolicy,
    pub web_render_scale_mode: WebRenderScaleMode,
    pub web_fixed_render_scale: f64,
    pub web_max_render_scale: f64,
    /// How many times its initial size UI text starts at where the reader's
    /// system setting is not followed or not reported.
    pub default_text_scale: f32,
    /// Whether UI text follows the text size the reader set for every app.
    pub follow_system_text_scale: bool,
    /// Whether UI motion starts reduced where the reader's system setting is
    /// not followed or not reported.
    pub default_reduced_motion: bool,
    /// Whether UI motion follows the reader's system-wide reduced-motion
    /// setting.
    pub follow_system_reduced_motion: bool,
}

impl Default for PlayerSettings {
    fn default() -> Self {
        Self {
            default_width: 1920,
            default_height: 1080,
            fullscreen_mode: WindowMode::Windowed,
            resizable: true,
            transparent: false,
            decorations: true,
            click_through: false,
            fit_primary_monitor: false,
            always_on_top: false,
            present_mode: PresentMode::On,
            target_frame_rate: -1,
            frame_update_mode: FrameUpdateMode::Continuous,
            frame_render_mode: FrameRenderMode::Continuous,
            run_in_background: true,
            color_space: ColorSpace::Linear,
            default_cursor_visible: true,
            default_cursor_lock_mode: CursorLockMode::None,
            web_canvas_resize_policy: WebCanvasResizePolicy::Browser,
            web_render_scale_mode: WebRenderScaleMode::DevicePixelRatio,
            web_fixed_render_scale: 1.0,
            web_max_render_scale: 2.0,
            default_text_scale: 1.0,
            follow_system_text_scale: true,
            default_reduced_motion: false,
            follow_system_reduced_motion: true,
        }
    }
}

impl Resource for PlayerSettings {}

impl SettingsProvider for PlayerSettings {
    const KEY: &'static str = "player";
    const TYPE_NAME: Option<&'static str> = Some("acacia.app.playersettings");
    const SCOPE: crate::SettingsScope = crate::SettingsScope::Player;

    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        let config: Self = from_value(Value::Table(table.clone()))?;
        config.validate_web_scaling()?.validate_text_scale()
    }

    fn prepare_apply(self, world: &acacia_ecs::World) -> Result<PreparedSettingsApply, SettingsError> {
        let demand = world.get_resource::<FrameDemand>().map(|demand| demand.clone());
        let update_mode = self.frame_update_mode;
        let render_mode = self.frame_render_mode;
        Ok(alloc::boxed::Box::new(move |world| {
            if let Some(demand) = demand {
                demand.set_update_mode(update_mode);
                demand.set_render_mode(render_mode);
            } else {
                world.insert_resource(FrameDemand::new(update_mode, render_mode));
            }
            world.insert_resource(self);
        }))
    }
}

#[cfg(any(feature = "authoring", test))]
impl AuthoringSettingsProvider for PlayerSettings {
    const DISPLAY_NAME: &'static str = "Player";

    fn to_value_table(&self) -> Result<Table, SettingsError> {
        let value = to_value(self)?;
        match value {
            Value::Table(table) => Ok(table),
            _ => unreachable!("PlayerSettings serializes to a value table"),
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
                            key: "present_mode".to_string(),
                            label: "Present Mode".to_string(),
                            field_type: SettingsFieldType::Enum,
                            tooltip: Some(
                                "How frames reach the display: off shows each at once and can tear, \
                                 on waits for each refresh, adaptive waits unless a frame is late, \
                                 mailbox shows the newest frame at each refresh"
                                    .to_string(),
                            ),
                            range: None,
                            variants: Some(vec![
                                "off".to_string(),
                                "on".to_string(),
                                "adaptive".to_string(),
                                "mailbox".to_string(),
                            ]),
                        },
                        SettingsFieldDef {
                            key: "target_frame_rate".to_string(),
                            label: "Target Frame Rate".to_string(),
                            field_type: SettingsFieldType::Int,
                            tooltip: Some(
                                "Positive target frame rate; non-positive values follow the display refresh when the present mode is on or adaptive, and run uncapped when it is off or mailbox"
                                    .to_string(),
                            ),
                            range: None,
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "frame_update_mode".to_string(),
                            label: "Update Mode".to_string(),
                            field_type: SettingsFieldType::Enum,
                            tooltip: Some(
                                "Run gameplay updates continuously or only when requested"
                                    .to_string(),
                            ),
                            range: None,
                            variants: Some(vec![
                                "continuous".to_string(),
                                "on_demand".to_string(),
                            ]),
                        },
                        SettingsFieldDef {
                            key: "frame_render_mode".to_string(),
                            label: "Render Mode".to_string(),
                            field_type: SettingsFieldType::Enum,
                            tooltip: Some(
                                "Render continuously or only when a frame is requested".to_string(),
                            ),
                            range: None,
                            variants: Some(vec![
                                "continuous".to_string(),
                                "on_demand".to_string(),
                            ]),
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
                SettingsSection {
                    title: "Accessibility".to_string(),
                    fields: vec![
                        SettingsFieldDef {
                            key: "default_text_scale".to_string(),
                            label: "Default Text Scale".to_string(),
                            field_type: SettingsFieldType::Float,
                            tooltip: Some(
                                "Times its initial size UI text starts at; rem and em sizes follow it, px sizes do not"
                                    .to_string(),
                            ),
                            range: Some(SettingsRange { min: 0.5, max: 4.0 }),
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "follow_system_text_scale".to_string(),
                            label: "Follow System Text Size".to_string(),
                            field_type: SettingsFieldType::Bool,
                            tooltip: Some(
                                "Use the text size the player set for every app where the platform reports one"
                                    .to_string(),
                            ),
                            range: None,
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "default_reduced_motion".to_string(),
                            label: "Default Reduced Motion".to_string(),
                            field_type: SettingsFieldType::Bool,
                            tooltip: Some("Start UI motion reduced, as prefers-reduced-motion: reduce".to_string()),
                            range: None,
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "follow_system_reduced_motion".to_string(),
                            label: "Follow System Reduced Motion".to_string(),
                            field_type: SettingsFieldType::Bool,
                            tooltip: Some(
                                "Use the player's system-wide reduced-motion setting where the platform reports one"
                                    .to_string(),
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

impl PlayerSettings {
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

    fn validate_text_scale(self) -> Result<Self, SettingsError> {
        if !self.default_text_scale.is_finite() || self.default_text_scale <= 0.0 {
            return Err(SettingsError::InvalidValue {
                field: "default_text_scale".to_string(),
                message: "must be a positive finite number".to_string(),
            });
        }
        Ok(self)
    }
}

#[cfg(test)]
#[path = "tests/player_settings/mod.rs"]
mod tests;
