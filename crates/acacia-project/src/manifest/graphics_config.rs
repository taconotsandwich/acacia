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
    AllowFallback,
    Require,
}

impl GraphicsSoftwareAdapterPolicy {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Forbid => "forbid",
            Self::AllowFallback => "allow_fallback",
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
    #[serde(default)]
    pub adapter_index: Option<u32>,
}

impl Default for GraphicsSection {
    fn default() -> Self {
        Self {
            device_preference: GraphicsDevicePreference::Auto,
            software_adapter: GraphicsSoftwareAdapterPolicy::Forbid,
            adapter_index: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_adapter_selection_to_auto_without_software_fallback() {
        let section = GraphicsSection::default();
        assert_eq!(section.device_preference, GraphicsDevicePreference::Auto);
        assert_eq!(
            section.software_adapter,
            GraphicsSoftwareAdapterPolicy::Forbid
        );
        assert_eq!(section.adapter_index, None);
    }
}
