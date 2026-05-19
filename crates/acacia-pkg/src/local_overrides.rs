use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::error::PkgError;

#[derive(Debug, Default)]
pub struct LocalOverrides {
    pub overrides: HashMap<String, PathBuf>,
}

#[derive(Deserialize)]
struct LocalOverridesFile {
    #[serde(default)]
    overrides: HashMap<String, OverrideEntry>,
}

#[derive(Deserialize)]
struct OverrideEntry {
    path: PathBuf,
}

impl LocalOverrides {
    pub fn load(project_dir: &Path) -> Result<Self, PkgError> {
        let path = project_dir.join("acacia.local.toml");
        if !path.exists() {
            return Ok(Self::default());
        }
        let content = std::fs::read_to_string(&path)?;
        let file: LocalOverridesFile =
            toml::from_str(&content).map_err(|e| PkgError::ManifestParseError {
                path: path.clone(),
                reason: e.to_string(),
            })?;
        let overrides = file
            .overrides
            .into_iter()
            .map(|(name, entry)| (name, entry.path))
            .collect();
        Ok(Self { overrides })
    }

    pub fn get(&self, name: &str) -> Option<&Path> {
        self.overrides.get(name).map(|p| p.as_path())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_returns_empty_when_file_absent() {
        let dir = tempfile::tempdir().unwrap();
        let overrides = LocalOverrides::load(dir.path()).unwrap();
        assert!(overrides.overrides.is_empty());
    }

    #[test]
    fn load_parses_overrides() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("acacia.local.toml"),
            r#"
[overrides]
pixel-fx = { path = "../pixel-fx" }
ui-toolkit = { path = "../ui-toolkit" }
"#,
        )
        .unwrap();

        let overrides = LocalOverrides::load(dir.path()).unwrap();
        assert_eq!(overrides.overrides.len(), 2);
        assert_eq!(overrides.get("pixel-fx").unwrap(), Path::new("../pixel-fx"));
        assert_eq!(
            overrides.get("ui-toolkit").unwrap(),
            Path::new("../ui-toolkit")
        );
    }

    #[test]
    fn get_returns_none_for_missing() {
        let overrides = LocalOverrides::default();
        assert!(overrides.get("nonexistent").is_none());
    }
}
