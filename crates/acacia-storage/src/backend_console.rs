use super::{PersistenceBackend, PersistenceError};

pub trait ConsolePersistenceProvider: Send + Sync {
    fn read_save_bytes(&self, key: &str) -> Result<Option<Vec<u8>>, PersistenceError>;
    fn write_save_bytes(&self, key: &str, data: &[u8]) -> Result<(), PersistenceError>;
    fn delete_save_bytes(&self, key: &str) -> Result<(), PersistenceError>;
    fn list_save_keys(&self, prefix: &str) -> Result<Vec<String>, PersistenceError>;
}

pub struct ConsoleSdkBackend<P> {
    provider: P,
}

impl<P> ConsoleSdkBackend<P>
where
    P: ConsolePersistenceProvider,
{
    pub fn new(provider: P) -> Self {
        Self { provider }
    }

    pub fn provider(&self) -> &P {
        &self.provider
    }
}

impl<P> PersistenceBackend for ConsoleSdkBackend<P>
where
    P: ConsolePersistenceProvider,
{
    fn read(&self, key: &str) -> Result<Option<Vec<u8>>, PersistenceError> {
        validate_key(key)?;
        self.provider.read_save_bytes(key)
    }

    fn write(&self, key: &str, data: &[u8]) -> Result<(), PersistenceError> {
        validate_key(key)?;
        self.provider.write_save_bytes(key, data)
    }

    fn delete(&self, key: &str) -> Result<(), PersistenceError> {
        validate_key(key)?;
        self.provider.delete_save_bytes(key)
    }

    fn list_keys(&self, prefix: &str) -> Result<Vec<String>, PersistenceError> {
        validate_prefix(prefix)?;
        let mut keys = self.provider.list_save_keys(prefix)?;
        keys.retain(|key| key.starts_with(prefix));
        keys.sort();
        Ok(keys)
    }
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

fn validate_prefix(prefix: &str) -> Result<(), PersistenceError> {
    let trimmed = prefix.strip_suffix('/').unwrap_or(prefix);
    if prefix.starts_with('/')
        || prefix.contains("..")
        || (!trimmed.is_empty() && trimmed.split('/').any(str::is_empty))
    {
        return Err(PersistenceError::InvalidKey(prefix.to_string()));
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/backend_console/mod.rs"]
mod tests;
