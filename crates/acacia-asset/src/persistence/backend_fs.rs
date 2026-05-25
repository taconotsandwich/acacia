use std::fs::{self, File};
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use super::{PersistenceBackend, PersistenceError};

pub struct FilesystemBackend {
    root: PathBuf,
}

impl FilesystemBackend {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn for_app(app_name: &str) -> Result<Self, PersistenceError> {
        let safe_name = sanitize_app_name(app_name);
        let Some(base) = dirs::data_dir() else {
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
        if key.is_empty() {
            return Err(PersistenceError::InvalidKey(key.to_string()));
        }

        let rel = Path::new(key);
        if rel.is_absolute() {
            return Err(PersistenceError::InvalidKey(key.to_string()));
        }

        for component in rel.components() {
            if !matches!(component, Component::Normal(_)) {
                return Err(PersistenceError::InvalidKey(key.to_string()));
            }
        }

        Ok(self.root.join(rel))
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
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }

        let file_name = path
            .file_name()
            .ok_or_else(|| PersistenceError::InvalidKey(key.to_string()))?
            .to_string_lossy();
        let tmp_path = path.with_file_name(format!("{file_name}.tmp"));

        let result = (|| -> Result<(), PersistenceError> {
            let mut file = File::create(&tmp_path)?;
            file.write_all(data)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp_path, &path)?;
            Ok(())
        })();

        if result.is_err() {
            let _ = fs::remove_file(&tmp_path);
        }

        result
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
        visit_files(&self.root, &self.root, &mut keys, self)?;
        keys.retain(|key| key.starts_with(prefix));
        keys.sort();
        Ok(keys)
    }
}

fn visit_files(
    root: &Path,
    current: &Path,
    keys: &mut Vec<String>,
    backend: &FilesystemBackend,
) -> Result<(), PersistenceError> {
    for entry in fs::read_dir(current)? {
        let entry = entry?;
        let path = entry.path();
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            visit_files(root, &path, keys, backend)?;
        } else if file_type.is_file() {
            if let Some(key) = backend.relative_key(&path) {
                keys.push(key);
            }
        }
    }
    Ok(())
}

fn sanitize_app_name(app_name: &str) -> String {
    let mut out = String::with_capacity(app_name.len().max(1));
    for ch in app_name.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        "acacia".to_string()
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filesystem_backend_rejects_parent_traversal() {
        let dir = tempfile::tempdir().unwrap();
        let backend = FilesystemBackend::new(dir.path());
        let err = backend.write("../slot.toml", b"bad").unwrap_err();
        assert!(matches!(err, PersistenceError::InvalidKey(_)));
    }

    #[test]
    fn filesystem_backend_lists_nested_keys() {
        let dir = tempfile::tempdir().unwrap();
        let backend = FilesystemBackend::new(dir.path());
        backend.write("saves/slot_0.toml", b"zero").unwrap();
        backend.write("saves/slot_1.toml", b"one").unwrap();
        backend.write("options.toml", b"options").unwrap();

        let keys = backend.list_keys("saves/").unwrap();
        assert_eq!(keys, vec!["saves/slot_0.toml", "saves/slot_1.toml"]);
    }
}
