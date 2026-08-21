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
#[path = "tests/local_overrides/mod.rs"]
mod tests;
