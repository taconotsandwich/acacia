use std::process::Command;

use serde::{Deserialize, Serialize};

/// Cargo feature selection for one native plugin, shared by inspection and
/// shipping builds so both resolve the same script and extension graph.
#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct NativePluginFeatures {
    #[serde(rename = "default-features")]
    pub default_features: bool,
    pub features: Vec<String>,
}

impl Default for NativePluginFeatures {
    fn default() -> Self {
        Self {
            default_features: true,
            features: Vec::new(),
        }
    }
}

impl NativePluginFeatures {
    pub fn selected(&self, server: bool, tests: bool) -> Self {
        let mut selected = self.clone();
        if server {
            selected.default_features = false;
            selected.features.push("server".to_owned());
        }
        if tests {
            selected.features.push("acacia-tests".to_owned());
        }
        selected.features.sort();
        selected.features.dedup();
        selected
    }

    pub fn configure(&self, command: &mut Command) {
        if !self.default_features {
            command.arg("--no-default-features");
        }
        if !self.features.is_empty() {
            command.arg("--features").arg(self.features.join(","));
        }
    }

    pub fn dependency_fields(&self) -> toml::Table {
        let mut fields = toml::Table::new();
        if !self.default_features {
            fields.insert("default-features".to_owned(), false.into());
        }
        if !self.features.is_empty() {
            fields.insert(
                "features".to_owned(),
                toml::Value::Array(self.features.iter().cloned().map(Into::into).collect()),
            );
        }
        fields
    }
}
