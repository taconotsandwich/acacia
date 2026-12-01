use acacia_core::{DevicePreference, SoftwareAdapterPolicy};
use serde::{Deserialize, Deserializer, Serialize};

fn deserialize_manifest_software_adapter<'de, D>(deserializer: D) -> Result<SoftwareAdapterPolicy, D::Error>
where
    D: Deserializer<'de>,
{
    match SoftwareAdapterPolicy::deserialize(deserializer)? {
        SoftwareAdapterPolicy::Forbid => Ok(SoftwareAdapterPolicy::Forbid),
        SoftwareAdapterPolicy::Require => Ok(SoftwareAdapterPolicy::Require),
        SoftwareAdapterPolicy::Allow => Err(serde::de::Error::unknown_variant("allow", &["forbid", "require"])),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphicsSection {
    #[serde(default)]
    pub device_preference: DevicePreference,
    #[serde(default, deserialize_with = "deserialize_manifest_software_adapter")]
    pub software_adapter: SoftwareAdapterPolicy,
}

impl Default for GraphicsSection {
    fn default() -> Self {
        Self {
            device_preference: DevicePreference::Auto,
            software_adapter: SoftwareAdapterPolicy::Forbid,
        }
    }
}

#[cfg(test)]
#[path = "../tests/manifest/graphics_config/mod.rs"]
mod tests;
