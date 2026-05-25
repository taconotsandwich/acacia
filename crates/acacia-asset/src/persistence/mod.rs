mod options;
mod saves;
mod toml_bridge;

mod backend_console;
#[cfg(not(target_arch = "wasm32"))]
mod backend_fs;
mod backend_protected;
#[cfg(target_arch = "wasm32")]
mod backend_web;

use acacia_core::Resource;
use std::sync::Arc;

#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;

pub use backend_console::{ConsolePersistenceProvider, ConsoleSdkBackend};
#[cfg(not(target_arch = "wasm32"))]
pub use backend_fs::FilesystemBackend;
pub use backend_protected::{
    PersistenceEncryption, PersistenceIntegrity, PersistenceProtection, ProtectedBackend,
};
#[cfg(target_arch = "wasm32")]
pub use backend_web::LocalStorageBackend;
pub use options::{OptionsDocument, OptionsEntry};
pub use saves::{SaveDocument, SaveSlotInfo};
pub use toml_bridge::{decode_fields, encode_fields, FieldType};

#[derive(Debug, thiserror::Error)]
pub enum PersistenceError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("TOML parse error: {0}")]
    Toml(#[from] toml::de::Error),
    #[error("TOML serialize error: {0}")]
    TomlSer(#[from] toml::ser::Error),
    #[error("UTF-8 decode error: {0}")]
    Utf8(#[from] std::string::FromUtf8Error),
    #[error("invalid persistence key: {0}")]
    InvalidKey(String),
    #[error("slot index {slot_index} is outside configured range 0..{max_save_slots}")]
    InvalidSlot {
        slot_index: u32,
        max_save_slots: u32,
    },
    #[error("invalid persistence data: {0}")]
    InvalidData(String),
}

pub trait PersistenceBackend: Send + Sync {
    fn read(&self, key: &str) -> Result<Option<Vec<u8>>, PersistenceError>;
    fn write(&self, key: &str, data: &[u8]) -> Result<(), PersistenceError>;
    fn delete(&self, key: &str) -> Result<(), PersistenceError>;
    fn list_keys(&self, prefix: &str) -> Result<Vec<String>, PersistenceError>;
}

pub struct PersistenceManager {
    backend: Arc<dyn PersistenceBackend>,
    max_save_slots: u32,
}

impl Clone for PersistenceManager {
    fn clone(&self) -> Self {
        Self {
            backend: self.backend.clone(),
            max_save_slots: self.max_save_slots,
        }
    }
}

impl Resource for PersistenceManager {}

impl PersistenceManager {
    pub fn new(backend: impl PersistenceBackend + 'static, max_save_slots: u32) -> Self {
        Self {
            backend: Arc::new(backend),
            max_save_slots,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn filesystem(root: impl Into<PathBuf>, max_save_slots: u32) -> Self {
        Self::new(FilesystemBackend::new(root), max_save_slots)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn desktop(app_name: &str, max_save_slots: u32) -> Result<Self, PersistenceError> {
        Ok(Self::new(
            FilesystemBackend::for_app(app_name)?,
            max_save_slots,
        ))
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn desktop_with_protection(
        app_name: &str,
        max_save_slots: u32,
        protection: PersistenceProtection,
    ) -> Result<Self, PersistenceError> {
        Ok(Self::new(
            ProtectedBackend::new(FilesystemBackend::for_app(app_name)?, protection),
            max_save_slots,
        ))
    }

    #[cfg(target_arch = "wasm32")]
    pub fn local_storage(app_name: &str, max_save_slots: u32) -> Result<Self, PersistenceError> {
        Ok(Self::new(
            LocalStorageBackend::for_app(app_name)?,
            max_save_slots,
        ))
    }

    #[cfg(target_arch = "wasm32")]
    pub fn local_storage_with_protection(
        app_name: &str,
        max_save_slots: u32,
        protection: PersistenceProtection,
    ) -> Result<Self, PersistenceError> {
        Ok(Self::new(
            ProtectedBackend::new(LocalStorageBackend::for_app(app_name)?, protection),
            max_save_slots,
        ))
    }

    pub fn max_save_slots(&self) -> u32 {
        self.max_save_slots
    }

    fn save_slot_key(&self, slot_index: u32) -> Result<String, PersistenceError> {
        if slot_index >= self.max_save_slots {
            return Err(PersistenceError::InvalidSlot {
                slot_index,
                max_save_slots: self.max_save_slots,
            });
        }

        Ok(format!("saves/slot_{slot_index}.toml"))
    }

    pub fn write_save(
        &self,
        slot_index: u32,
        schema_version: u32,
        data: toml::value::Table,
        metadata: std::collections::BTreeMap<String, String>,
    ) -> Result<SaveSlotInfo, PersistenceError> {
        saves::write_save(self, slot_index, schema_version, data, metadata)
    }

    pub fn read_save(&self, slot_index: u32) -> Result<Option<SaveDocument>, PersistenceError> {
        saves::read_save(self, slot_index)
    }

    pub fn save_exists(&self, slot_index: u32) -> Result<bool, PersistenceError> {
        let key = self.save_slot_key(slot_index)?;
        self.backend.read(&key).map(|data| data.is_some())
    }

    pub fn delete_save(&self, slot_index: u32) -> Result<(), PersistenceError> {
        let key = self.save_slot_key(slot_index)?;
        self.backend.delete(&key)
    }

    pub fn list_save_slots(&self) -> Result<Vec<SaveSlotInfo>, PersistenceError> {
        saves::list_save_slots(self)
    }

    pub fn write_options(
        &self,
        type_id: u32,
        data: toml::value::Table,
    ) -> Result<(), PersistenceError> {
        options::write_options(self, type_id, data)
    }

    pub fn read_options(
        &self,
        type_id: u32,
    ) -> Result<Option<toml::value::Table>, PersistenceError> {
        options::read_options(self, type_id)
    }

    pub fn reset_options(&self, type_id: u32) -> Result<(), PersistenceError> {
        options::reset_options(self, type_id)
    }

    fn backend(&self) -> &dyn PersistenceBackend {
        self.backend.as_ref()
    }
}
