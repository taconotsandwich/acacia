use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use acacia_binary::binary_io::{checked_u32_len, read_bytes, read_i64, read_u32, read_u64, write_i64, write_u32};
use acacia_core::engine::options_changed_handle;
use acacia_core::persistence::validate_persistence_name;
use acacia_core::{OptionsChangedHandle, Resource, SaveTask};
use acacia_tree::{LoadMode, Table, TreeObject, VERSION_KEY};

use super::{
    PersistenceBackend, PersistenceError, clock::now_unix_seconds, expect_end, expect_magic, from_binary_error, invalid,
};
use crate::worker::{Operation, Outcome, Worker};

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

/// The options as the store knows them, under one lock so the cache and the
/// writes never disagree on which save came last.
struct Stored {
    /// Each type's bytes: the document as read when the store was built, with
    /// every save since laid over it. A failed read is kept, and every read
    /// and save returns its error rather than overwrite what the file holds.
    types: Result<BTreeMap<u64, Arc<[u8]>>, PersistenceError>,
    /// The types whose last save no write has carried to the backend yet.
    unwritten: BTreeMap<u64, Arc<[u8]>>,
    /// The result of the write queued for the saves made since the last
    /// write started, while that write waits to start.
    waiting: Option<Outcome<()>>,
}

struct OptionsState {
    stored: Mutex<Stored>,
    listeners: Mutex<Vec<Listener>>,
    next_handle: AtomicU64,
    /// The types saved since the last [`Options::dispatch_changes`].
    pending_changes: Mutex<Vec<u64>>,
    /// The types saved since the managed side last drained them.
    pending_managed_changes: Mutex<Vec<u64>>,
}

/// One subscription to the saves of `type_id`.
#[derive(Clone)]
struct Listener {
    handle: OptionsChangedHandle,
    type_id: u64,
    handler: RawOptionsHandler,
}

/// Queue `type_id` for delivery, once however often it was saved.
fn queue_change(pending: &Mutex<Vec<u64>>, type_id: u64) {
    let mut pending = pending.lock().unwrap_or_else(PoisonError::into_inner);
    if !pending.contains(&type_id) {
        pending.push(type_id);
    }
}

impl OptionsState {
    fn lock_stored(&self) -> MutexGuard<'_, Stored> {
        self.stored.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lock_listeners(&self) -> MutexGuard<'_, Vec<Listener>> {
        self.listeners.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Typed and raw options, kept in one document in a [`PersistenceBackend`].
///
/// The document is read once, when the store is built; reads come from that
/// cache and never touch the backend. A save updates the cache at once and
/// writes on the store's worker: the saves made before a write starts all
/// go in that one write.
pub struct Options {
    backend: Arc<dyn PersistenceBackend>,
    worker: Arc<Worker>,
    state: Arc<OptionsState>,
}

impl Clone for Options {
    fn clone(&self) -> Self {
        Self {
            backend: self.backend.clone(),
            worker: self.worker.clone(),
            state: self.state.clone(),
        }
    }
}

impl Resource for Options {}

impl Options {
    /// Read the options document from `backend`; the store's writes run on
    /// `worker`.
    pub(crate) fn load(backend: Arc<dyn PersistenceBackend>, worker: Arc<Worker>) -> Self {
        let types = load_document(backend.as_ref()).map(|document| {
            document
                .types
                .into_iter()
                .map(|(type_id, entry)| (type_id, Arc::from(entry.data)))
                .collect()
        });
        Self {
            backend,
            worker,
            state: Arc::new(OptionsState {
                stored: Mutex::new(Stored {
                    types,
                    unwritten: BTreeMap::new(),
                    waiting: None,
                }),
                listeners: Mutex::new(Vec::new()),
                next_handle: AtomicU64::new(1),
                pending_changes: Mutex::new(Vec::new()),
                pending_managed_changes: Mutex::new(Vec::new()),
            }),
        }
    }

    /// The stored options of `T`, read Strict, or `T::default()` when none
    /// are stored. Nothing is written.
    pub fn get<T: TreeObject>(&self) -> Result<T, PersistenceError> {
        match self.stored_bytes(T::TYPE_ID)? {
            Some(bytes) => Ok(acacia_tree::read(&bytes, LoadMode::Strict)?),
            None => Ok(T::default()),
        }
    }

    /// Save `options` as the options of `T`, queue the change for the
    /// handlers, and return the task of the write that carries them.
    pub fn save<T: TreeObject>(&self, options: &mut T) -> Result<SaveTask<()>, PersistenceError> {
        let bytes = acacia_tree::write(options)?;
        self.save_raw(T::TYPE_ID, bytes)
    }

    /// Save `T::default()` as the options of `T`.
    pub fn reset<T: TreeObject>(&self) -> Result<SaveTask<()>, PersistenceError> {
        self.save(&mut T::default())
    }

    /// Set one stored field of `T` back to its `T::default()` value and save
    /// the updated options; [`Self::get`] returns them at once.
    pub fn reset_field<T: TreeObject>(&self, field_name: &str) -> Result<SaveTask<()>, PersistenceError> {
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
        self.save(&mut current)
    }

    /// Subscribe to the saves of `T`, resets among them. `handler` runs in the
    /// next [`Self::dispatch_changes`], once for all the saves since the last
    /// one, with the options as they are then.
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

    /// The stored bytes of `type_id`, from the cache.
    pub fn load_raw(&self, type_id: u64) -> Result<Option<Vec<u8>>, PersistenceError> {
        Ok(self.stored_bytes(type_id)?.map(|bytes| bytes.to_vec()))
    }

    /// Register a raw byte listener for `type_id`, called as the handlers of
    /// [`Self::on_changed`] are.
    pub fn on_changed_raw(&self, type_id: u64, handler: RawOptionsHandler) -> OptionsChangedHandle {
        let handle = options_changed_handle(self.state.next_handle.fetch_add(1, Ordering::Relaxed));
        self.state.lock_listeners().push(Listener {
            handle,
            type_id,
            handler,
        });
        handle
    }

    /// Run the handlers of every type saved since the last call, in the order
    /// the types were first saved and, for one type, the order the handlers
    /// subscribed. The engine calls it once a frame on the script thread. A
    /// handler may use these options: a save it makes runs the handlers in the
    /// next call, and one it removes does not run any more.
    pub fn dispatch_changes(&self) {
        let pending = std::mem::take(
            &mut *self
                .state
                .pending_changes
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        );
        for type_id in pending {
            let listeners: Vec<Listener> = self
                .state
                .lock_listeners()
                .iter()
                .filter(|listener| listener.type_id == type_id)
                .cloned()
                .collect();
            for listener in listeners {
                let subscribed = self
                    .state
                    .lock_listeners()
                    .iter()
                    .any(|current| current.handle == listener.handle);
                if let (true, Ok(Some(bytes))) = (subscribed, self.stored_bytes(type_id)) {
                    (listener.handler)(&bytes);
                }
            }
        }
    }

    /// Remove the subscription `handle`, answering whether it was still there.
    pub fn remove_on_changed(&self, handle: OptionsChangedHandle) -> bool {
        let mut listeners = self.state.lock_listeners();
        let before = listeners.len();
        listeners.retain(|listener| listener.handle != handle);
        listeners.len() != before
    }

    /// Inspect or drain the ids of the options types saved since the managed
    /// side last drained them, whichever language saved them.
    ///
    /// When the pending list fits in `capacity`, it is drained and returned
    /// with `true`. Otherwise the pending list is kept intact and a snapshot is
    /// returned with `false` so the caller can allocate a larger buffer.
    pub fn drain_managed_changes(&self, capacity: usize) -> (Vec<u64>, bool) {
        let mut pending = self
            .state
            .pending_managed_changes
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if pending.len() <= capacity {
            (std::mem::take(&mut *pending), true)
        } else {
            (pending.clone(), false)
        }
    }

    fn stored_bytes(&self, type_id: u64) -> Result<Option<Arc<[u8]>>, PersistenceError> {
        let stored = self.state.lock_stored();
        let types = stored.types.as_ref().map_err(Clone::clone)?;
        Ok(types.get(&type_id).cloned())
    }

    /// Save raw encoded options bytes for `type_id`: update the cache, queue
    /// the change for the handlers of both languages, and return the task of
    /// the write.
    pub fn save_raw(&self, type_id: u64, data: Vec<u8>) -> Result<SaveTask<()>, PersistenceError> {
        let bytes: Arc<[u8]> = Arc::from(data);
        let (task, queued) = {
            let mut stored = self.state.lock_stored();
            let Stored {
                types,
                unwritten,
                waiting,
            } = &mut *stored;
            types
                .as_mut()
                .map_err(|error| error.clone())?
                .insert(type_id, bytes.clone());
            unwritten.insert(type_id, bytes);
            match waiting {
                Some(outcome) => (outcome.shared_task(), None),
                None => {
                    let outcome = Outcome::new();
                    *waiting = Some(outcome.clone());
                    (outcome.shared_task(), Some(outcome))
                }
            }
        };
        queue_change(&self.state.pending_changes, type_id);
        queue_change(&self.state.pending_managed_changes, type_id);
        if let Some(outcome) = queued {
            let backend = self.backend.clone();
            let state = self.state.clone();
            self.worker.queue(
                Operation::Write,
                move || write_unwritten(backend.as_ref(), &state),
                move |result| outcome.complete(result),
            );
        }
        Ok(task)
    }
}

/// The write behind every options save. It lays the unwritten saves over the
/// document as the backend holds it now, so a type another process saved
/// since this store was built keeps what that process wrote. A failed write
/// leaves its saves unwritten, for the next write to carry.
fn write_unwritten(backend: &dyn PersistenceBackend, state: &OptionsState) -> Result<(), PersistenceError> {
    let writing = {
        let mut stored = state.lock_stored();
        stored.waiting = None;
        stored.unwritten.clone()
    };
    let mut document = load_document(backend)?;
    let timestamp_unix_seconds = now_unix_seconds();
    for (type_id, data) in &writing {
        document.types.insert(
            *type_id,
            OptionsEntry {
                timestamp_unix_seconds,
                data: data.to_vec(),
            },
        );
    }
    backend.write(OPTIONS_KEY, &encode_document(&document)?)?;
    let mut stored = state.lock_stored();
    for (type_id, data) in writing {
        if stored
            .unwritten
            .get(&type_id)
            .is_some_and(|latest| Arc::ptr_eq(latest, &data))
        {
            stored.unwritten.remove(&type_id);
        }
    }
    Ok(())
}

fn load_document(backend: &dyn PersistenceBackend) -> Result<OptionsDocument, PersistenceError> {
    let Some(bytes) = backend.read(OPTIONS_KEY)? else {
        return Ok(OptionsDocument::default());
    };
    decode_document(&bytes)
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
