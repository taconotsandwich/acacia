use std::fs;
use std::path::{Component, Path, PathBuf};

use super::{PersistenceBackend, PersistenceError, sanitize_app_name, validate_key};

pub struct FilesystemBackend {
    root: PathBuf,
}

impl FilesystemBackend {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn for_app(app_name: &str) -> Result<Self, PersistenceError> {
        let safe_name = sanitize_app_name(app_name);
        let Some(base) = acacia_paths::data_dir() else {
            return Err(PersistenceError::InvalidData(
                "platform data directory is unavailable".to_string(),
            ));
        };
        Ok(Self::new(base.join(safe_name)))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn path_for_key(&self, key: &str) -> Result<PathBuf, PersistenceError> {
        validate_key(key)?;
        Ok(self.root.join(key))
    }

    fn relative_key(&self, path: &Path) -> Option<String> {
        let rel = path.strip_prefix(&self.root).ok()?;
        let mut parts = Vec::new();
        for component in rel.components() {
            let Component::Normal(part) = component else {
                return None;
            };
            parts.push(part.to_string_lossy().into_owned());
        }
        Some(parts.join("/"))
    }
}

impl PersistenceBackend for FilesystemBackend {
    fn read(&self, key: &str) -> Result<Option<Vec<u8>>, PersistenceError> {
        let path = self.path_for_key(key)?;
        match fs::read(path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err.into()),
        }
    }

    fn write(&self, key: &str, data: &[u8]) -> Result<(), PersistenceError> {
        let path = self.path_for_key(key)?;
        acacia_paths::durable_fs::atomic_write(&path, data)?;
        Ok(())
    }

    fn delete(&self, key: &str) -> Result<(), PersistenceError> {
        let path = self.path_for_key(key)?;
        match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err.into()),
        }
    }

    fn list_keys(&self, prefix: &str) -> Result<Vec<String>, PersistenceError> {
        if !self.root.exists() {
            return Ok(Vec::new());
        }

        let mut keys = Vec::new();
        visit_files(&self.root, &mut keys, self)?;
        keys.retain(|key| key.starts_with(prefix));
        keys.sort();
        Ok(keys)
    }
}

fn visit_files(current: &Path, keys: &mut Vec<String>, backend: &FilesystemBackend) -> Result<(), PersistenceError> {
    for entry in fs::read_dir(current)? {
        let entry = entry?;
        let path = entry.path();
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            visit_files(&path, keys, backend)?;
        } else if file_type.is_file()
            && let Some(key) = backend.relative_key(&path)
        {
            keys.push(key);
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/backend_fs/mod.rs"]
mod tests;
