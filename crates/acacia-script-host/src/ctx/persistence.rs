//! The persistence seam: save slots, options documents, and persistence
//! schemas, reached through the host image that owns the persistence store.
//!
//! A Rust script reaches the host store through [`PersistenceSeam`], carried by
//! every [`ScriptSeams`](super::ScriptSeams). The seam finds the world's store
//! once, as a [`PersistenceStore`]; the [`SaveSystem`], [`Options`] and
//! [`PersistenceRegistry`] handles hold it and need no world after that, so a
//! script may move them to any thread. The runtime registers its seam via
//! [`register_persistence_seam`]; a build with no registered seam answers
//! [`PersistenceError::Unavailable`].

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;

use acacia_core::__private::sync::Mutex;
pub use acacia_core::{
    AutoSaveConfig, OptionsChangedHandle, PersistenceError, PersistenceFieldSchema, PersistenceTypeSchema,
    RawAutoSaveConfig, SaveDocument, SaveMetadata, SaveReadResult, SaveSlotInfo, SaveStorageAvailability,
    SaveStorageStatus, SaveTask,
};
use acacia_ecs::World;

use super::ScriptCtx;

mod options;
mod registry;
mod saves;

pub use options::{Options, OptionsType};
pub use registry::PersistenceRegistry;
pub use saves::SaveSystem;

static REGISTERED_SEAM: Mutex<Option<PersistenceSeam>> = Mutex::new(None);

/// Register the host process's [`PersistenceSeam`], returned by
/// [`PersistenceSeam::default`].
pub fn register_persistence_seam(seam: PersistenceSeam) {
    *REGISTERED_SEAM.lock() = Some(seam);
}

/// Clear any registered [`PersistenceSeam`], reverting [`PersistenceSeam::default`]
/// to [`PersistenceSeam::unavailable`].
pub fn clear_persistence_seam() {
    *REGISTERED_SEAM.lock() = None;
}

impl ScriptCtx<'_> {
    /// The save slots of the world's persistence store, the slots the managed
    /// `SaveSystem` reads and writes. The handle holds the store, not the
    /// world, so it may be kept and used on any thread.
    pub fn save_system(&self) -> SaveSystem {
        SaveSystem::new(self.persistence_store())
    }

    /// The options documents of the world's persistence store, the documents
    /// the managed `Options` reads and writes. The handle holds the store, not
    /// the world, so it may be kept and used on any thread.
    pub fn options(&self) -> Options {
        Options::new(self.persistence_store())
    }

    /// The persistence schema registry of the world's persistence store.
    pub fn persistence_registry(&self) -> PersistenceRegistry {
        PersistenceRegistry::new(self.persistence_store())
    }

    fn persistence_store(&self) -> ReachedStore {
        ReachedStore(self.seams().persistence().store(self.world_ref()))
    }
}

/// The metadata pairs a save is stored with.
pub type MetadataPairs = BTreeMap<String, String>;

/// Raw options change callback type crossing the persistence seam.
pub type RawOptionsChangedHandler = Arc<dyn Fn(&[u8]) + Send + Sync>;

/// One persistence store as the image that owns it exposes it: the raw save,
/// options and schema operations, with no world.
///
/// The host implements it over its store and hands it out through
/// [`PersistenceSeam::store`]. Every method may run on any thread.
pub trait PersistenceStore: Send + Sync {
    /// Write `data` into `slot` with `metadata`, on the calling thread.
    fn write_save(&self, slot: u32, data: Vec<u8>, metadata: MetadataPairs) -> Result<(), PersistenceError>;

    /// The save in `slot`, or `None` when the slot is empty.
    fn read_save(&self, slot: u32) -> Result<Option<SaveDocument>, PersistenceError>;

    /// Whether `slot` holds a save.
    fn save_exists(&self, slot: u32) -> Result<bool, PersistenceError>;

    /// Delete the save in `slot`.
    fn delete_slot(&self, slot: u32) -> Result<(), PersistenceError>;

    /// Every occupied slot, in slot order.
    fn list_slots(&self) -> Result<Vec<SaveSlotInfo>, PersistenceError>;

    /// Whether the store can currently be reached.
    fn get_storage_status(&self) -> SaveStorageStatus;

    /// Configure or clear automatic saves.
    fn configure_auto_save(&self, config: Option<RawAutoSaveConfig>) -> Result<(), PersistenceError>;

    /// Start writing `data` into `slot` with `metadata` on the store's worker.
    fn write_save_async(
        &self,
        slot: u32,
        data: Vec<u8>,
        metadata: MetadataPairs,
    ) -> Result<SaveTask<()>, PersistenceError>;

    /// Start reading the save in `slot` on the store's worker.
    fn read_save_async(&self, slot: u32) -> Result<SaveTask<Option<SaveDocument>>, PersistenceError>;

    /// Start listing the occupied slots on the store's worker.
    fn list_slots_async(&self) -> Result<SaveTask<Vec<SaveSlotInfo>>, PersistenceError>;

    /// Start checking whether `slot` holds a save on the store's worker.
    fn exists_async(&self, slot: u32) -> Result<SaveTask<bool>, PersistenceError>;

    /// Start deleting the save in `slot` on the store's worker.
    fn delete_slot_async(&self, slot: u32) -> Result<SaveTask<()>, PersistenceError>;

    /// Save `data` as the options of `type_id`, returning the task of the
    /// write that carries it.
    fn save_options(&self, type_id: u64, data: Vec<u8>) -> Result<SaveTask<()>, PersistenceError>;

    /// The stored options of `type_id`, or `None` when none are stored.
    fn load_options(&self, type_id: u64) -> Result<Option<Vec<u8>>, PersistenceError>;

    /// Register a raw listener for saves of `type_id`. It runs on the thread
    /// that saves.
    fn on_options_changed(&self, type_id: u64, handler: RawOptionsChangedHandler) -> OptionsChangedHandle;

    /// Remove a listener of `type_id`, answering whether it was registered.
    fn remove_options_changed(&self, type_id: u64, handle: OptionsChangedHandle) -> bool;

    /// Register an options type schema.
    fn register_options_schema(&self, type_id: u64, schema: PersistenceTypeSchema) -> Result<(), PersistenceError>;

    /// Register a save type schema.
    fn register_save_schema(&self, schema: PersistenceTypeSchema) -> Result<(), PersistenceError>;

    /// Every registered options schema, sorted by canonical name.
    fn get_options_schemas(&self) -> Vec<PersistenceTypeSchema>;

    /// Every registered save schema, sorted by canonical name.
    fn get_save_schemas(&self) -> Vec<PersistenceTypeSchema>;
}

/// The store a handle reached, or why it reached none.
#[derive(Clone)]
struct ReachedStore(Result<Arc<dyn PersistenceStore>, PersistenceError>);

impl ReachedStore {
    /// The store, or the error every call on a handle without one answers.
    fn get(&self) -> Result<&dyn PersistenceStore, PersistenceError> {
        self.0.as_deref().map_err(Clone::clone)
    }

    /// The store's status, or unavailable with the reason it was not reached.
    fn storage_status(&self) -> SaveStorageStatus {
        match &self.0 {
            Ok(store) => store.get_storage_status(),
            Err(error) => SaveStorageStatus::unavailable(error.to_string()),
        }
    }
}

type StoreFn = fn(&World) -> Result<Arc<dyn PersistenceStore>, PersistenceError>;

/// How a [`ScriptCtx`](super::ScriptCtx) finds the world's persistence store:
/// a pointer into the image that owns it.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct PersistenceSeam {
    store: StoreFn,
}

impl PersistenceSeam {
    /// A seam whose `store` hands out the store a world holds.
    pub const fn new(store: StoreFn) -> Self {
        Self { store }
    }

    /// A seam that reaches nothing: every store it is asked for is
    /// [`PersistenceError::Unavailable`].
    pub fn unavailable() -> Self {
        Self {
            store: |_| Err(PersistenceError::Unavailable),
        }
    }

    /// The persistence store `world` holds.
    pub fn store(&self, world: &World) -> Result<Arc<dyn PersistenceStore>, PersistenceError> {
        (self.store)(world)
    }

    /// Run `f` with [`SaveSystem`], [`Options`], and [`PersistenceRegistry`]
    /// handles on the store this seam finds in a standalone empty world.
    pub fn with_views<R>(self, f: impl FnOnce(SaveSystem, Options, PersistenceRegistry) -> R) -> R {
        let store = ReachedStore(self.store(&World::new()));
        f(
            SaveSystem::new(store.clone()),
            Options::new(store.clone()),
            PersistenceRegistry::new(store),
        )
    }
}

impl Default for PersistenceSeam {
    /// Returns the registered host seam when one has been installed, else
    /// [`Self::unavailable`].
    fn default() -> Self {
        REGISTERED_SEAM.lock().unwrap_or_else(Self::unavailable)
    }
}
