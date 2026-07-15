use std::collections::HashMap;
use std::path::{Path, PathBuf};

use acacia_paths::AcaciaPaths;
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
        let paths = AcaciaPaths::discover()?;
        Self::load_from_paths(project_dir, &paths)
    }

    pub fn load_from_paths(project_dir: &Path, paths: &AcaciaPaths) -> Result<Self, PkgError> {
        let path = paths.package_overrides_file(project_dir);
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
            .map(|(name, entry)| {
                let path = if entry.path.is_relative() {
                    project_dir.join(entry.path)
                } else {
                    entry.path
                };
                (name, path)
            })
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
        let paths = AcaciaPaths::from_root(dir.path().join("user"));
        let overrides = LocalOverrides::load_from_paths(dir.path(), &paths).unwrap();
        assert!(overrides.overrides.is_empty());
    }

    #[test]
    fn project_local_override_file_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AcaciaPaths::from_root(dir.path().join("user"));
        std::fs::write(
            dir.path().join("acacia.local.toml"),
            "[overrides]\npixel-fx = { path = \"../pixel-fx\" }\n",
        )
        .unwrap();

        let overrides = LocalOverrides::load_from_paths(dir.path(), &paths).unwrap();

        assert!(overrides.overrides.is_empty());
    }

    #[test]
    fn load_parses_overrides() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AcaciaPaths::from_root(dir.path().join("user"));
        let overrides_path = paths.package_overrides_file(dir.path());
        std::fs::create_dir_all(overrides_path.parent().unwrap()).unwrap();
        std::fs::write(
            overrides_path,
            r#"
[overrides]
pixel-fx = { path = "../pixel-fx" }
ui-toolkit = { path = "../ui-toolkit" }
"#,
        )
        .unwrap();

        let overrides = LocalOverrides::load_from_paths(dir.path(), &paths).unwrap();
        assert_eq!(overrides.overrides.len(), 2);
        assert_eq!(
            overrides.get("pixel-fx").unwrap(),
            dir.path().join("../pixel-fx")
        );
        assert_eq!(
            overrides.get("ui-toolkit").unwrap(),
            dir.path().join("../ui-toolkit")
        );
    }

    #[test]
    fn get_returns_none_for_missing() {
        let overrides = LocalOverrides::default();
        assert!(overrides.get("nonexistent").is_none());
    }
}
