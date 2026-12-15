use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use acacia_binary::binary_io::{checked_u32_len, read_bytes, read_i64, read_u32, read_u64, write_i64, write_u32};
use acacia_core::persistence::validate_persistence_name;
use acacia_core::{OptionsChangedHandle, Resource};
use acacia_tree::{LoadMode, Table, TreeObject, VERSION_KEY};

use super::{
    PersistenceBackend, PersistenceError, clock::now_unix_seconds, expect_end, expect_magic, from_binary_error, invalid,
};

const OPTIONS_KEY: &str = "options.bin";
const MAGIC: &[u8; 4] = b"ACOP";
const FORMAT: u32 = 0;

type RawOptionsHandler = Arc<dyn Fn(&[u8]) + Send + Sync>;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct OptionsDocument {
    pub types: BTreeMap<u64, OptionsEntry>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OptionsEntry {
    pub timestamp_unix_seconds: i64,
    /// The options value tree, as `acacia_binary::binary_value` bytes.
    pub data: Vec<u8>,
}

struct OptionsState {
    write_gate: Mutex<()>,
    cache: Mutex<BTreeMap<u64, Vec<u8>>>,
    listeners: Mutex<BTreeMap<u64, Vec<(OptionsChangedHandle, RawOptionsHandler)>>>,
    next_handle: AtomicU64,
    pending_managed_changes: Mutex<Vec<u64>>,
}

impl Default for OptionsState {
    fn default() -> Self {
        Self {
            write_gate: Mutex::new(()),
            cache: Mutex::new(BTreeMap::new()),
            listeners: Mutex::new(BTreeMap::new()),
            next_handle: AtomicU64::new(1),
            pending_managed_changes: Mutex::new(Vec::new()),
        }
    }
}

/// Typed and raw options store backed by a [`PersistenceBackend`].
pub struct Options {
    backend: Arc<dyn PersistenceBackend>,
    state: Arc<OptionsState>,
}

impl Clone for Options {
    fn clone(&self) -> Self {
        Self {
            backend: self.backend.clone(),
            state: self.state.clone(),
        }
    }
}

impl Resource for Options {}

impl Options {
    /// Create an options store over `backend`.
    pub fn new(backend: Arc<dyn PersistenceBackend>) -> Self {
        Self {
            backend,
            state: Arc::new(OptionsState::default()),
        }
    }

    /// Return the stored options of `T` (read Strict), persisting and returning
    /// `T::default()` when no entry is stored yet.
    pub fn get<T: TreeObject>(&self) -> Result<T, PersistenceError> {
        if let Some(bytes) = self.load_raw(T::TYPE_ID)? {
            return Ok(acacia_tree::read(&bytes, LoadMode::Strict)?);
        }
        let mut defaults = T::default();
        let bytes = acacia_tree::write(&mut defaults)?;
        self.write_entry(T::TYPE_ID, bytes, false)?;
        Ok(defaults)
    }

    /// Persist `options` for `T`, updating the cache and notifying listeners.
    pub fn save<T: TreeObject>(&self, options: &mut T) -> Result<(), PersistenceError> {
        let bytes = acacia_tree::write(options)?;
        self.save_raw(T::TYPE_ID, bytes)
    }

    /// Reset `T` to `T::default()`, persist it, notify listeners, and return it.
    pub fn reset<T: TreeObject>(&self) -> Result<T, PersistenceError> {
        let mut defaults = T::default();
        self.save(&mut defaults)?;
        Ok(defaults)
    }

    /// Reset one stored field of `T` back to its `T::default()` value, persist
    /// the updated options, notify listeners, and return the updated value.
    pub fn reset_field<T: TreeObject>(&self, field_name: &str) -> Result<T, PersistenceError> {
        validate_persistence_name(field_name, "An options field name")?;
        let mut defaults = acacia_tree::write_table(&mut T::default())?;
        let value = defaults
            .remove(field_name)
            .ok_or_else(|| PersistenceError::InvalidArgument(format!("{} stores no field '{field_name}'.", T::NAME)))?;
        let mut one = Table::new();
        one.insert(field_name.to_string(), value);
        if let Some(version) = defaults.remove(VERSION_KEY) {
            one.insert(VERSION_KEY.to_string(), version);
        }
        let mut current = self.get::<T>()?;
        acacia_tree::read_table_into(&one, &mut current, LoadMode::Strict)?;
        self.save(&mut current)?;
        Ok(current)
    }

    /// Subscribe to synchronous change notifications whenever `T` is saved or reset.
    pub fn on_changed<T: TreeObject + 'static>(
        &self,
        handler: impl Fn(&T) + Send + Sync + 'static,
    ) -> Result<OptionsChangedHandle, PersistenceError> {
        let raw: RawOptionsHandler = Arc::new(move |bytes: &[u8]| {
            if let Ok(value) = acacia_tree::read::<T>(bytes, LoadMode::Strict) {
                handler(&value);
            }
        });
        Ok(self.on_changed_raw(T::TYPE_ID, raw))
    }

    /// Unsubscribe a handler previously registered via [`Self::on_changed`].
    pub fn remove_on_changed<T: TreeObject + 'static>(
        &self,
        handle: OptionsChangedHandle,
    ) -> Result<bool, PersistenceError> {
        Ok(self.remove_on_changed_raw(T::TYPE_ID, handle))
    }

    /// Read raw encoded options bytes for `type_id`, consulting the cache first.
    pub fn load_raw(&self, type_id: u64) -> Result<Option<Vec<u8>>, PersistenceError> {
        if let Ok(cache) = self.state.cache.lock()
            && let Some(bytes) = cache.get(&type_id)
        {
            return Ok(Some(bytes.clone()));
        }
        let _turn = self
            .state
            .write_gate
            .lock()
            .map_err(|_| PersistenceError::InvalidData("options write lock poisoned".to_string()))?;
        let document = self.load_options_document()?;
        let data = document.types.get(&type_id).map(|entry| entry.data.clone());
        if let Some(bytes) = &data
            && let Ok(mut cache) = self.state.cache.lock()
        {
            cache.insert(type_id, bytes.clone());
        }
        Ok(data)
    }

    /// Write raw encoded options bytes for `type_id`, updating the cache,
    /// queuing a change notification for managed C# callers, and invoking Rust
    /// listeners synchronously after releasing all locks.
    pub fn save_raw(&self, type_id: u64, data: Vec<u8>) -> Result<(), PersistenceError> {
        self.write_entry(type_id, data.clone(), true)?;
        self.notify_listeners(type_id, &data);
        Ok(())
    }

    /// Write raw encoded options bytes originating from managed C#: updates the
    /// cache and notifies Rust listeners without re-queuing a managed change.
    pub fn save_raw_from_managed(&self, type_id: u64, data: Vec<u8>) -> Result<(), PersistenceError> {
        self.write_entry(type_id, data.clone(), false)?;
        self.notify_listeners(type_id, &data);
        Ok(())
    }

    /// Delete the stored options entry for `type_id` and evict it from the cache.
    pub fn reset_raw(&self, type_id: u64) -> Result<(), PersistenceError> {
        let _turn = self
            .state
            .write_gate
            .lock()
            .map_err(|_| PersistenceError::InvalidData("options write lock poisoned".to_string()))?;
        let mut document = self.load_options_document()?;
        document.types.remove(&type_id);
        if document.types.is_empty() {
            self.backend.delete(OPTIONS_KEY)?;
        } else {
            self.write_options_document(&document)?;
        }
        if let Ok(mut cache) = self.state.cache.lock() {
            cache.remove(&type_id);
        }
        Ok(())
    }

    /// Register a raw byte listener for `type_id`.
    pub fn on_changed_raw(&self, type_id: u64, handler: RawOptionsHandler) -> OptionsChangedHandle {
        let handle = OptionsChangedHandle::new(self.state.next_handle.fetch_add(1, Ordering::Relaxed));
        if let Ok(mut listeners) = self.state.listeners.lock() {
            listeners.entry(type_id).or_default().push((handle, handler));
        }
        handle
    }

    /// Remove a raw byte listener previously registered for `type_id`.
    pub fn remove_on_changed_raw(&self, type_id: u64, handle: OptionsChangedHandle) -> bool {
        let Ok(mut listeners) = self.state.listeners.lock() else {
            return false;
        };
        let Some(entries) = listeners.get_mut(&type_id) else {
            return false;
        };
        let before = entries.len();
        entries.retain(|(existing, _)| *existing != handle);
        let removed = entries.len() != before;
        if entries.is_empty() {
            listeners.remove(&type_id);
        }
        removed
    }

    /// Inspect or drain Rust-originated options type ids waiting for C# sync.
    ///
    /// When the pending list fits in `capacity`, it is drained and returned
    /// with `true`. Otherwise the pending list is kept intact and a snapshot is
    /// returned with `false` so the caller can allocate a larger buffer.
    pub fn drain_managed_changes(&self, capacity: usize) -> (Vec<u64>, bool) {
        let Ok(mut pending) = self.state.pending_managed_changes.lock() else {
            return (Vec::new(), true);
        };
        if pending.len() <= capacity {
            (std::mem::take(&mut *pending), true)
        } else {
            (pending.clone(), false)
        }
    }

    fn write_entry(&self, type_id: u64, data: Vec<u8>, queue_managed_change: bool) -> Result<(), PersistenceError> {
        let _turn = self
            .state
            .write_gate
            .lock()
            .map_err(|_| PersistenceError::InvalidData("options write lock poisoned".to_string()))?;
        let mut document = self.load_options_document()?;
        document.types.insert(
            type_id,
            OptionsEntry {
                timestamp_unix_seconds: now_unix_seconds(),
                data: data.clone(),
            },
        );
        self.write_options_document(&document)?;
        if let Ok(mut cache) = self.state.cache.lock() {
            cache.insert(type_id, data);
        }
        if queue_managed_change
            && let Ok(mut pending) = self.state.pending_managed_changes.lock()
            && !pending.contains(&type_id)
        {
            pending.push(type_id);
        }
        Ok(())
    }

    fn notify_listeners(&self, type_id: u64, bytes: &[u8]) {
        let snapshot: Vec<RawOptionsHandler> = self
            .state
            .listeners
            .lock()
            .ok()
            .and_then(|listeners| {
                listeners
                    .get(&type_id)
                    .map(|entries| entries.iter().map(|(_, handler)| handler.clone()).collect())
            })
            .unwrap_or_default();
        for handler in snapshot {
            handler(bytes);
        }
    }

    fn load_options_document(&self) -> Result<OptionsDocument, PersistenceError> {
        let Some(bytes) = self.backend.read(OPTIONS_KEY)? else {
            return Ok(OptionsDocument::default());
        };
        decode_document(&bytes)
    }

    fn write_options_document(&self, document: &OptionsDocument) -> Result<(), PersistenceError> {
        let encoded = encode_document(document)?;
        self.backend.write(OPTIONS_KEY, &encoded)
    }

    #[cfg(test)]
    fn backend(&self) -> &dyn PersistenceBackend {
        self.backend.as_ref()
    }
}

fn encode_document(document: &OptionsDocument) -> Result<Vec<u8>, PersistenceError> {
    let mut output = Vec::new();
    output.extend_from_slice(MAGIC);
    write_u32(&mut output, FORMAT);
    write_u32(
        &mut output,
        checked_u32_len(document.types.len(), "options type count").map_err(from_binary_error)?,
    );
    for (type_id, entry) in &document.types {
        output.extend_from_slice(&type_id.to_le_bytes());
        write_i64(&mut output, entry.timestamp_unix_seconds);
        write_u32(
            &mut output,
            checked_u32_len(entry.data.len(), "options payload").map_err(from_binary_error)?,
        );
        output.extend_from_slice(&entry.data);
    }
    Ok(output)
}

fn decode_document(input: &[u8]) -> Result<OptionsDocument, PersistenceError> {
    let mut pos = 0;
    expect_magic(input, &mut pos, MAGIC)?;
    let format = read_u32(input, &mut pos).map_err(from_binary_error)?;
    if format != FORMAT {
        return Err(invalid(format!(
            "options file: unsupported version {format}; expected {FORMAT}"
        )));
    }

    let count = read_u32(input, &mut pos).map_err(from_binary_error)?;
    let mut types = BTreeMap::new();
    for _ in 0..count {
        let type_id = read_u64(input, &mut pos).map_err(from_binary_error)?;
        let timestamp_unix_seconds = read_i64(input, &mut pos).map_err(from_binary_error)?;
        let data_len = read_u32(input, &mut pos).map_err(from_binary_error)? as usize;
        let data = read_bytes(input, &mut pos, data_len)
            .map_err(from_binary_error)?
            .to_vec();
        if types
            .insert(
                type_id,
                OptionsEntry {
                    timestamp_unix_seconds,
                    data,
                },
            )
            .is_some()
        {
            return Err(invalid(format!("duplicate options type id {type_id}")));
        }
    }
    expect_end(input, pos)?;
    Ok(OptionsDocument { types })
}

#[cfg(test)]
#[path = "tests/options/mod.rs"]
mod tests;
