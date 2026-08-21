use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GraphicsDevicePreference {
    #[default]
    Auto,
    Performance,
    Efficiency,
}

impl GraphicsDevicePreference {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Performance => "performance",
            Self::Efficiency => "efficiency",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GraphicsSoftwareAdapterPolicy {
    #[default]
    Forbid,
    Require,
}

impl GraphicsSoftwareAdapterPolicy {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Forbid => "forbid",
            Self::Require => "require",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphicsSection {
    #[serde(default)]
    pub device_preference: GraphicsDevicePreference,
    #[serde(default)]
    pub software_adapter: GraphicsSoftwareAdapterPolicy,
}

impl Default for GraphicsSection {
    fn default() -> Self {
        Self {
            device_preference: GraphicsDevicePreference::Auto,
            software_adapter: GraphicsSoftwareAdapterPolicy::Forbid,
        }
    }
}

#[cfg(test)]
#[path = "../tests/manifest/graphics_config/mod.rs"]
mod tests;
