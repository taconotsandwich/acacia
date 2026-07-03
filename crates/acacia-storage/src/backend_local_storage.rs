use std::path::{Component, Path};

use base64::Engine;

use super::{PersistenceBackend, PersistenceError};

pub struct LocalStorageBackend {
    namespace: String,
}

impl LocalStorageBackend {
    pub fn for_app(app_name: &str) -> Self {
        Self {
            namespace: format!("acacia:{}:", sanitize_app_name(app_name)),
        }
    }

    fn storage(&self) -> Result<web_sys::Storage, PersistenceError> {
        let window = web_sys::window().ok_or_else(|| {
            PersistenceError::InvalidData("browser window is unavailable".to_string())
        })?;
        window
            .local_storage()
            .map_err(|err| PersistenceError::InvalidData(format!("{err:?}")))?
            .ok_or_else(|| {
                PersistenceError::InvalidData("browser localStorage is unavailable".to_string())
            })
    }

    fn storage_key(&self, key: &str) -> Result<String, PersistenceError> {
        validate_key(key)?;
        Ok(format!("{}{}", self.namespace, key))
    }

    fn strip_namespace(&self, key: &str) -> Option<String> {
        key.strip_prefix(&self.namespace).map(str::to_string)
    }
}

impl PersistenceBackend for LocalStorageBackend {
    fn read(&self, key: &str) -> Result<Option<Vec<u8>>, PersistenceError> {
        let storage = self.storage()?;
        let storage_key = self.storage_key(key)?;
        let Some(encoded) = storage
            .get_item(&storage_key)
            .map_err(|err| PersistenceError::InvalidData(format!("{err:?}")))?
        else {
            return Ok(None);
        };
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(|err| PersistenceError::InvalidData(err.to_string()))?;
        Ok(Some(bytes))
    }

    fn write(&self, key: &str, data: &[u8]) -> Result<(), PersistenceError> {
        let storage = self.storage()?;
        let storage_key = self.storage_key(key)?;
        let encoded = base64::engine::general_purpose::STANDARD.encode(data);
        storage
            .set_item(&storage_key, &encoded)
            .map_err(|err| PersistenceError::InvalidData(format!("{err:?}")))
    }

    fn delete(&self, key: &str) -> Result<(), PersistenceError> {
        let storage = self.storage()?;
        let storage_key = self.storage_key(key)?;
        storage
            .remove_item(&storage_key)
            .map_err(|err| PersistenceError::InvalidData(format!("{err:?}")))
    }

    fn list_keys(&self, prefix: &str) -> Result<Vec<String>, PersistenceError> {
        validate_key(prefix)?;
        let storage = self.storage()?;
        let len = storage
            .length()
            .map_err(|err| PersistenceError::InvalidData(format!("{err:?}")))?;
        let mut keys = Vec::new();
        for index in 0..len {
            let Some(storage_key) = storage
                .key(index)
                .map_err(|err| PersistenceError::InvalidData(format!("{err:?}")))?
            else {
                continue;
            };
            let Some(key) = self.strip_namespace(&storage_key) else {
                continue;
            };
            if key.starts_with(prefix) {
                keys.push(key);
            }
        }
        keys.sort();
        Ok(keys)
    }
}

fn validate_key(key: &str) -> Result<(), PersistenceError> {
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
