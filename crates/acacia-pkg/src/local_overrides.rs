use std::collections::HashMap;
use std::io::Write;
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
    pub fn file_path(project_dir: &Path) -> Result<PathBuf, PkgError> {
        let paths = AcaciaPaths::discover()?;
        Ok(Self::file_path_from_paths(project_dir, &paths))
    }

    pub fn file_path_from_paths(project_dir: &Path, paths: &AcaciaPaths) -> PathBuf {
        paths.package_overrides_file(project_dir)
    }

    pub fn ensure_file(project_dir: &Path) -> Result<PathBuf, PkgError> {
        let paths = AcaciaPaths::discover()?;
        Self::ensure_file_from_paths(project_dir, &paths)
    }

    pub fn ensure_file_from_paths(
        project_dir: &Path,
        paths: &AcaciaPaths,
    ) -> Result<PathBuf, PkgError> {
        let path = Self::file_path_from_paths(project_dir, paths);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => file.write_all(b"[overrides]\n")?,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
        Ok(path)
    }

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

    #[test]
    fn ensure_file_creates_a_stable_non_destructive_template() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AcaciaPaths::from_root(dir.path().join("user"));
        let expected = LocalOverrides::file_path_from_paths(dir.path(), &paths);

        let created = LocalOverrides::ensure_file_from_paths(dir.path(), &paths).unwrap();
        assert_eq!(created, expected);
        assert_eq!(std::fs::read_to_string(&created).unwrap(), "[overrides]\n");

        std::fs::write(&created, "[overrides]\nfoo = { path = '../foo' }\n").unwrap();
        let returned = LocalOverrides::ensure_file_from_paths(dir.path(), &paths).unwrap();
        assert_eq!(returned, created);
        assert_eq!(
            std::fs::read_to_string(returned).unwrap(),
            "[overrides]\nfoo = { path = '../foo' }\n"
        );
    }
}
