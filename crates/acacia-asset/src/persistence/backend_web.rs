use super::{PersistenceBackend, PersistenceError};

const DEFAULT_QUOTA_BYTES: usize = 5 * 1024 * 1024;

pub struct LocalStorageBackend {
    prefix: String,
    max_value_bytes: usize,
}

impl LocalStorageBackend {
    pub fn new(
        prefix: impl Into<String>,
        max_value_bytes: usize,
    ) -> Result<Self, PersistenceError> {
        let backend = Self {
            prefix: prefix.into(),
            max_value_bytes,
        };
        backend.storage()?;
        Ok(backend)
    }

    pub fn for_app(app_name: &str) -> Result<Self, PersistenceError> {
        Self::new(
            format!("acacia_{}_", sanitize_app_name(app_name)),
            DEFAULT_QUOTA_BYTES,
        )
    }

    fn storage(&self) -> Result<web_sys::Storage, PersistenceError> {
        let window = web_sys::window().ok_or_else(|| {
            PersistenceError::InvalidData("browser window is unavailable".to_string())
        })?;
        window
            .local_storage()
            .map_err(js_error)?
            .ok_or_else(|| PersistenceError::InvalidData("localStorage is unavailable".to_string()))
    }

    fn storage_key(&self, key: &str) -> Result<String, PersistenceError> {
        validate_key(key)?;
        Ok(format!("{}{}", self.prefix, storage_suffix(key)))
    }
}

impl PersistenceBackend for LocalStorageBackend {
    fn read(&self, key: &str) -> Result<Option<Vec<u8>>, PersistenceError> {
        let storage = self.storage()?;
        let key = self.storage_key(key)?;
        let Some(value) = storage.get_item(&key).map_err(js_error)? else {
            return Ok(None);
        };
        Ok(Some(value.into_bytes()))
    }

    fn write(&self, key: &str, data: &[u8]) -> Result<(), PersistenceError> {
        if data.len() > self.max_value_bytes {
            return Err(PersistenceError::InvalidData(format!(
                "localStorage value for '{key}' exceeds {} bytes",
                self.max_value_bytes
            )));
        }

        let storage = self.storage()?;
        let key = self.storage_key(key)?;
        let value = std::str::from_utf8(data)
            .map_err(|err| PersistenceError::InvalidData(err.to_string()))?;
        storage.set_item(&key, value).map_err(js_error)
    }

    fn delete(&self, key: &str) -> Result<(), PersistenceError> {
        let storage = self.storage()?;
        let key = self.storage_key(key)?;
        storage.remove_item(&key).map_err(js_error)
    }

    fn list_keys(&self, prefix: &str) -> Result<Vec<String>, PersistenceError> {
        let storage = self.storage()?;
        let len = storage.length().map_err(js_error)?;
        let mut keys = Vec::new();
        for index in 0..len {
            let Some(storage_key) = storage.key(index).map_err(js_error)? else {
                continue;
            };
            let Some(suffix) = storage_key.strip_prefix(&self.prefix) else {
                continue;
            };
            let Some(key) = logical_key(suffix) else {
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

fn storage_suffix(key: &str) -> String {
    if key == "options.toml" {
        return "options".to_string();
    }

    if let Some(slot_index) = slot_index_from_key(key) {
        return format!("save_{slot_index}");
    }

    key.replace('/', "_")
}

fn logical_key(storage_suffix: &str) -> Option<String> {
    if storage_suffix == "options" {
        return Some("options.toml".to_string());
    }

    let slot_index = storage_suffix.strip_prefix("save_")?;
    if slot_index.parse::<u32>().is_err() {
        return None;
    }
    Some(format!("saves/slot_{slot_index}.toml"))
}

fn slot_index_from_key(key: &str) -> Option<u32> {
    let slot_index = key.strip_prefix("saves/slot_")?.strip_suffix(".toml")?;
    slot_index.parse().ok()
}

fn validate_key(key: &str) -> Result<(), PersistenceError> {
    if key.is_empty()
        || key.starts_with('/')
        || key.contains("..")
        || key.split('/').any(str::is_empty)
    {
        return Err(PersistenceError::InvalidKey(key.to_string()));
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

fn js_error(value: wasm_bindgen::JsValue) -> PersistenceError {
    PersistenceError::InvalidData(format!("{value:?}"))
}
