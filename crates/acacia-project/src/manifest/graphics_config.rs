use serde::{Deserialize, Serialize};

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum GraphicsBackend {
    #[default]
    Wgpu,
    Metal,
}

impl GraphicsBackend {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Wgpu => "wgpu",
            Self::Metal => "metal",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphicsBackendTargets {
    #[serde(default)]
    pub default: GraphicsBackend,
    #[serde(default)]
    pub windows: Option<GraphicsBackend>,
    #[serde(default)]
    pub linux: Option<GraphicsBackend>,
    #[serde(default)]
    pub steamos: Option<GraphicsBackend>,
    #[serde(default)]
    pub fedora: Option<GraphicsBackend>,
    #[serde(default)]
    pub ubuntu: Option<GraphicsBackend>,
    #[serde(default)]
    pub macos: Option<GraphicsBackend>,
    #[serde(default)]
    pub android: Option<GraphicsBackend>,
    #[serde(default)]
    pub ios: Option<GraphicsBackend>,
    #[serde(default, rename = "ios-sim")]
    pub ios_simulator: Option<GraphicsBackend>,
    #[serde(default)]
    pub web: Option<GraphicsBackend>,
}

impl GraphicsBackendTargets {
    #[must_use]
    pub fn for_target(&self, target: &str) -> GraphicsBackend {
        let selected = match target {
            "windows" => self.windows,
            "linux" => self.linux,
            "steamos" => self.steamos,
            "fedora" => self.fedora,
            "ubuntu" => self.ubuntu,
            "macos" => self.macos,
            "android" => self.android,
            "ios" => self.ios,
            "ios-sim" => self.ios_simulator,
            "web" => self.web,
            _ => None,
        };
        selected.unwrap_or(self.default)
    }
}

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
    pub backend: GraphicsBackendTargets,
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
            backend: GraphicsBackendTargets::default(),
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
    fn defaults_every_target_to_wgpu() {
        let section = GraphicsSection::default();
        for target in ["windows", "linux", "macos", "android", "ios", "web"] {
            assert_eq!(section.backend.for_target(target), GraphicsBackend::Wgpu);
        }
    }

    #[test]
    fn platform_override_replaces_default_for_only_that_target() {
        let targets = GraphicsBackendTargets {
            macos: Some(GraphicsBackend::Metal),
            ..GraphicsBackendTargets::default()
        };
        assert_eq!(targets.for_target("macos"), GraphicsBackend::Metal);
        assert_eq!(targets.for_target("windows"), GraphicsBackend::Wgpu);
    }
}
