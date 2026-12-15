#![forbid(unsafe_code)]

mod clock;
mod options;
mod registry;
mod saves;

mod backend_console;
mod backend_fs;
#[cfg(target_arch = "wasm32")]
mod backend_local_storage;
mod backend_protected;

use acacia_binary::{BinaryError, binary_io::read_bytes};
use acacia_core::Resource;
use acacia_tree::{LoadMode, TreeObject};
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

pub use acacia_core::{
    AutoSaveConfig, OptionsChangedHandle, PersistenceError, PersistenceFieldSchema, PersistenceTypeSchema,
    SaveDocument, SaveMetadata, SaveReadResult, SaveSlotInfo, SaveStorageAvailability, SaveStorageStatus, SaveTask,
};
pub use backend_console::{ConsolePersistenceProvider, ConsoleSdkBackend};
pub use backend_fs::FilesystemBackend;
#[cfg(target_arch = "wasm32")]
pub use backend_local_storage::LocalStorageBackend;
pub use backend_protected::{PersistenceEncryption, PersistenceIntegrity, PersistenceProtection, ProtectedBackend};
pub use options::{Options, OptionsDocument, OptionsEntry};
pub use registry::PersistenceRegistry;
pub use saves::SAVE_SCHEMA;

pub(crate) fn validate_key(key: &str) -> Result<(), PersistenceError> {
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

pub(crate) fn sanitize_app_name(app_name: &str) -> String {
    let mut out = String::with_capacity(app_name.len().max(1));
    for ch in app_name.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() { "acacia".to_string() } else { out }
}

/// Every `acacia-binary` encode or decode failure is invalid persistence data.
pub(crate) fn from_binary_error(error: BinaryError) -> PersistenceError {
    PersistenceError::InvalidData(error.to_string())
}

pub(crate) fn invalid(message: impl Into<String>) -> PersistenceError {
    PersistenceError::InvalidData(message.into())
}

/// Read a document's four-byte magic and reject any other tag.
pub(crate) fn expect_magic(input: &[u8], pos: &mut usize, magic: &[u8; 4]) -> Result<(), PersistenceError> {
    if read_bytes(input, pos, magic.len()).map_err(from_binary_error)? == magic {
        Ok(())
    } else {
        Err(invalid("persistence document has invalid magic"))
    }
}

/// Reject bytes left over after a complete document.
pub(crate) fn expect_end(input: &[u8], pos: usize) -> Result<(), PersistenceError> {
    if pos == input.len() {
        Ok(())
    } else {
        Err(invalid("persistence document has trailing bytes"))
    }
}

pub trait PersistenceBackend: Send + Sync {
    fn read(&self, key: &str) -> Result<Option<Vec<u8>>, PersistenceError>;
    fn write(&self, key: &str, data: &[u8]) -> Result<(), PersistenceError>;
    fn delete(&self, key: &str) -> Result<(), PersistenceError>;
    fn list_keys(&self, prefix: &str) -> Result<Vec<String>, PersistenceError>;
}

pub struct SaveSystem {
    backend: Arc<dyn PersistenceBackend>,
    max_save_slots: u32,
}

impl Clone for SaveSystem {
    fn clone(&self) -> Self {
        Self {
            backend: self.backend.clone(),
            max_save_slots: self.max_save_slots,
        }
    }
}

impl Resource for SaveSystem {}

impl SaveSystem {
    pub fn new(backend: impl PersistenceBackend + 'static, max_save_slots: u32) -> Self {
        Self {
            backend: Arc::new(backend),
            max_save_slots,
        }
    }

    pub fn filesystem(root: impl Into<PathBuf>, max_save_slots: u32) -> Self {
        Self::new(FilesystemBackend::new(root), max_save_slots)
    }

    pub fn desktop(app_name: &str, max_save_slots: u32) -> Result<Self, PersistenceError> {
        Ok(Self::new(FilesystemBackend::for_app(app_name)?, max_save_slots))
    }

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
    pub fn browser(app_name: &str, max_save_slots: u32) -> Self {
        Self::new(LocalStorageBackend::for_app(app_name), max_save_slots)
    }

    pub fn max_save_slots(&self) -> u32 {
        self.max_save_slots
    }

    /// Build a sibling [`Options`] store sharing this save system's backend.
    pub fn options(&self) -> Options {
        Options::new(self.backend.clone())
    }

    fn save_slot_key(&self, slot_index: u32) -> Result<String, PersistenceError> {
        if slot_index >= self.max_save_slots {
            return Err(PersistenceError::InvalidSlot {
                slot_index,
                max_save_slots: self.max_save_slots,
            });
        }

        Ok(format!("saves/slot_{slot_index}.bin"))
    }

    /// Encode and write a typed save value into `slot_index`.
    pub fn write<T: TreeObject>(
        &self,
        slot_index: u32,
        data: &mut T,
        metadata: Option<&SaveMetadata>,
    ) -> Result<(), PersistenceError> {
        let bytes = acacia_tree::write(data)?;
        let pairs = match metadata {
            Some(metadata) => metadata.to_pairs()?,
            None => BTreeMap::new(),
        };
        self.write_raw(slot_index, bytes, pairs).map(drop)
    }

    /// Read and decode a typed save value from `slot_index` using Strict mode.
    pub fn read<T: TreeObject>(&self, slot_index: u32) -> Result<SaveReadResult<T>, PersistenceError> {
        let Some(document) = self.read_raw(slot_index)? else {
            return Ok(SaveReadResult::missing());
        };
        let value = acacia_tree::read(&document.data, LoadMode::Strict)?;
        Ok(SaveReadResult::found(value, document.schema_version))
    }

    /// Read a typed save value from `slot_index`, or return `T::default()` if the slot is empty.
    pub fn read_or_default<T: TreeObject>(&self, slot_index: u32) -> Result<T, PersistenceError> {
        let result = self.read::<T>(slot_index)?;
        Ok(result.data.unwrap_or_default())
    }

    pub fn write_raw(
        &self,
        slot_index: u32,
        data: Vec<u8>,
        metadata: BTreeMap<String, String>,
    ) -> Result<SaveSlotInfo, PersistenceError> {
        saves::write_save(self, slot_index, data, metadata)
    }

    pub fn read_raw(&self, slot_index: u32) -> Result<Option<SaveDocument>, PersistenceError> {
        saves::read_save(self, slot_index)
    }

    pub fn exists(&self, slot_index: u32) -> Result<bool, PersistenceError> {
        let key = self.save_slot_key(slot_index)?;
        self.backend.read(&key).map(|data| data.is_some())
    }

    pub fn delete_slot(&self, slot_index: u32) -> Result<(), PersistenceError> {
        let key = self.save_slot_key(slot_index)?;
        self.backend.delete(&key)
    }

    pub fn list_slots(&self) -> Result<Vec<SaveSlotInfo>, PersistenceError> {
        saves::list_save_slots(self)
    }

    fn backend(&self) -> &dyn PersistenceBackend {
        self.backend.as_ref()
    }
}
