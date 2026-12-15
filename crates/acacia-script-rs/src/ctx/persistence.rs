//! The persistence seam: save slots, options documents, and persistence
//! schemas, reached through the host image that owns the persistence store.
//!
//! A Rust script reaches the host store through [`PersistenceSeam`], carried by
//! every [`ScriptSeams`](super::ScriptSeams). The runtime registers its seam
//! via [`register_persistence_seam`]; a build with no registered seam answers
//! [`PersistenceError::Unavailable`].

use alloc::collections::BTreeMap;
use alloc::string::String;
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
    /// `SaveSystem` reads and writes.
    pub fn save_system(&self) -> SaveSystem<'_> {
        SaveSystem::new(*self.seams().persistence(), self.world_ref())
    }

    /// The options documents of the world's persistence store, the documents
    /// the managed `Options` reads and writes.
    pub fn options(&self) -> Options<'_> {
        Options::new(*self.seams().persistence(), self.world_ref())
    }

    /// The persistence schema registry of the world's persistence store.
    pub fn persistence_registry(&self) -> PersistenceRegistry<'_> {
        PersistenceRegistry::new(*self.seams().persistence(), self.world_ref())
    }
}

/// The metadata pairs a save is stored with.
pub type MetadataPairs = BTreeMap<String, String>;

/// Raw options change callback type crossing the persistence seam.
pub type RawOptionsChangedHandler = Arc<dyn Fn(&[u8]) + Send + Sync>;

type WriteSaveAsyncFn = fn(&World, u32, Vec<u8>, MetadataPairs) -> Result<SaveTask<()>, PersistenceError>;
type ReadSaveAsyncFn = fn(&World, u32) -> Result<SaveTask<Option<SaveDocument>>, PersistenceError>;

/// Named function table used to construct a [`PersistenceSeam`].
#[derive(Clone, Copy, Debug)]
pub struct PersistenceSeamFunctions {
    pub write_save: fn(&World, u32, &[u8], &MetadataPairs) -> Result<(), PersistenceError>,
    pub read_save: fn(&World, u32, &mut SaveDocument) -> Result<bool, PersistenceError>,
    pub save_exists: fn(&World, u32) -> Result<bool, PersistenceError>,
    pub delete_slot: fn(&World, u32) -> Result<(), PersistenceError>,
    pub list_slots: fn(&World, &mut Vec<SaveSlotInfo>) -> Result<(), PersistenceError>,
    pub get_storage_status: fn(&World) -> SaveStorageStatus,
    pub configure_auto_save: fn(&World, Option<RawAutoSaveConfig>) -> Result<(), PersistenceError>,
    pub write_save_async: WriteSaveAsyncFn,
    pub read_save_async: ReadSaveAsyncFn,
    pub list_slots_async: fn(&World) -> Result<SaveTask<Vec<SaveSlotInfo>>, PersistenceError>,
    pub exists_async: fn(&World, u32) -> Result<SaveTask<bool>, PersistenceError>,
    pub delete_slot_async: fn(&World, u32) -> Result<SaveTask<()>, PersistenceError>,
    pub save_options: fn(&World, u64, &[u8]) -> Result<(), PersistenceError>,
    pub load_options: fn(&World, u64, &mut Vec<u8>) -> Result<bool, PersistenceError>,
    pub reset_options: fn(&World, u64) -> Result<(), PersistenceError>,
    pub on_options_changed: fn(&World, u64, RawOptionsChangedHandler) -> Result<OptionsChangedHandle, PersistenceError>,
    pub remove_options_changed: fn(&World, u64, OptionsChangedHandle) -> Result<bool, PersistenceError>,
    pub register_options_schema: fn(&World, u64, PersistenceTypeSchema) -> Result<(), PersistenceError>,
    pub register_save_schema: fn(&World, PersistenceTypeSchema) -> Result<(), PersistenceError>,
    pub get_options_schemas: fn(&World, &mut Vec<PersistenceTypeSchema>) -> Result<(), PersistenceError>,
    pub get_save_schemas: fn(&World, &mut Vec<PersistenceTypeSchema>) -> Result<(), PersistenceError>,
}

/// The persistence operations a [`ScriptCtx`](super::ScriptCtx) issues, as
/// pointers into the image that owns the persistence store.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct PersistenceSeam {
    write_save: fn(&World, u32, &[u8], &MetadataPairs) -> Result<(), PersistenceError>,
    read_save: fn(&World, u32, &mut SaveDocument) -> Result<bool, PersistenceError>,
    save_exists: fn(&World, u32) -> Result<bool, PersistenceError>,
    delete_slot: fn(&World, u32) -> Result<(), PersistenceError>,
    list_slots: fn(&World, &mut Vec<SaveSlotInfo>) -> Result<(), PersistenceError>,
    get_storage_status: fn(&World) -> SaveStorageStatus,
    configure_auto_save: fn(&World, Option<RawAutoSaveConfig>) -> Result<(), PersistenceError>,
    write_save_async: WriteSaveAsyncFn,
    read_save_async: ReadSaveAsyncFn,
    list_slots_async: fn(&World) -> Result<SaveTask<Vec<SaveSlotInfo>>, PersistenceError>,
    exists_async: fn(&World, u32) -> Result<SaveTask<bool>, PersistenceError>,
    delete_slot_async: fn(&World, u32) -> Result<SaveTask<()>, PersistenceError>,
    save_options: fn(&World, u64, &[u8]) -> Result<(), PersistenceError>,
    load_options: fn(&World, u64, &mut Vec<u8>) -> Result<bool, PersistenceError>,
    reset_options: fn(&World, u64) -> Result<(), PersistenceError>,
    on_options_changed: fn(&World, u64, RawOptionsChangedHandler) -> Result<OptionsChangedHandle, PersistenceError>,
    remove_options_changed: fn(&World, u64, OptionsChangedHandle) -> Result<bool, PersistenceError>,
    register_options_schema: fn(&World, u64, PersistenceTypeSchema) -> Result<(), PersistenceError>,
    register_save_schema: fn(&World, PersistenceTypeSchema) -> Result<(), PersistenceError>,
    get_options_schemas: fn(&World, &mut Vec<PersistenceTypeSchema>) -> Result<(), PersistenceError>,
    get_save_schemas: fn(&World, &mut Vec<PersistenceTypeSchema>) -> Result<(), PersistenceError>,
}

impl PersistenceSeam {
    /// Construct a seam from an explicit table of host entry points.
    pub const fn new(functions: PersistenceSeamFunctions) -> Self {
        Self {
            write_save: functions.write_save,
            read_save: functions.read_save,
            save_exists: functions.save_exists,
            delete_slot: functions.delete_slot,
            list_slots: functions.list_slots,
            get_storage_status: functions.get_storage_status,
            configure_auto_save: functions.configure_auto_save,
            write_save_async: functions.write_save_async,
            read_save_async: functions.read_save_async,
            list_slots_async: functions.list_slots_async,
            exists_async: functions.exists_async,
            delete_slot_async: functions.delete_slot_async,
            save_options: functions.save_options,
            load_options: functions.load_options,
            reset_options: functions.reset_options,
            on_options_changed: functions.on_options_changed,
            remove_options_changed: functions.remove_options_changed,
            register_options_schema: functions.register_options_schema,
            register_save_schema: functions.register_save_schema,
            get_options_schemas: functions.get_options_schemas,
            get_save_schemas: functions.get_save_schemas,
        }
    }

    /// A seam that reaches nothing: every entry fails with
    /// [`PersistenceError::Unavailable`].
    pub fn unavailable() -> Self {
        Self {
            write_save: |_, _, _, _| Err(PersistenceError::Unavailable),
            read_save: |_, _, _| Err(PersistenceError::Unavailable),
            save_exists: |_, _| Err(PersistenceError::Unavailable),
            delete_slot: |_, _| Err(PersistenceError::Unavailable),
            list_slots: |_, _| Err(PersistenceError::Unavailable),
            get_storage_status: |_| {
                SaveStorageStatus::unavailable(String::from("this build reaches no persistence store"))
            },
            configure_auto_save: |_, _| Err(PersistenceError::Unavailable),
            write_save_async: |_, _, _, _| Err(PersistenceError::Unavailable),
            read_save_async: |_, _| Err(PersistenceError::Unavailable),
            list_slots_async: |_| Err(PersistenceError::Unavailable),
            exists_async: |_, _| Err(PersistenceError::Unavailable),
            delete_slot_async: |_, _| Err(PersistenceError::Unavailable),
            save_options: |_, _, _| Err(PersistenceError::Unavailable),
            load_options: |_, _, _| Err(PersistenceError::Unavailable),
            reset_options: |_, _| Err(PersistenceError::Unavailable),
            on_options_changed: |_, _, _| Err(PersistenceError::Unavailable),
            remove_options_changed: |_, _, _| Err(PersistenceError::Unavailable),
            register_options_schema: |_, _, _| Err(PersistenceError::Unavailable),
            register_save_schema: |_, _| Err(PersistenceError::Unavailable),
            get_options_schemas: |_, _| Err(PersistenceError::Unavailable),
            get_save_schemas: |_, _| Err(PersistenceError::Unavailable),
        }
    }

    /// Write `data` into `slot` with `metadata`.
    pub fn write_save(
        &self,
        world: &World,
        slot: u32,
        data: &[u8],
        metadata: &BTreeMap<String, String>,
    ) -> Result<(), PersistenceError> {
        (self.write_save)(world, slot, data, metadata)
    }

    /// Put the save in `slot` into `out`, answering whether there was one.
    /// `Ok(false)` leaves `out` untouched.
    pub fn read_save(&self, world: &World, slot: u32, out: &mut SaveDocument) -> Result<bool, PersistenceError> {
        (self.read_save)(world, slot, out)
    }

    /// Whether `slot` holds a save.
    pub fn save_exists(&self, world: &World, slot: u32) -> Result<bool, PersistenceError> {
        (self.save_exists)(world, slot)
    }

    /// Delete the save in `slot`.
    pub fn delete_slot(&self, world: &World, slot: u32) -> Result<(), PersistenceError> {
        (self.delete_slot)(world, slot)
    }

    /// Replace `out` with every occupied slot.
    pub fn list_slots(&self, world: &World, out: &mut Vec<SaveSlotInfo>) -> Result<(), PersistenceError> {
        (self.list_slots)(world, out)
    }

    /// Query storage availability for `world`.
    pub fn get_storage_status(&self, world: &World) -> SaveStorageStatus {
        (self.get_storage_status)(world)
    }

    /// Configure or clear automatic saves on `world`.
    pub fn configure_auto_save(
        &self,
        world: &World,
        config: Option<RawAutoSaveConfig>,
    ) -> Result<(), PersistenceError> {
        (self.configure_auto_save)(world, config)
    }

    /// Start an asynchronous save write.
    pub fn write_save_async(
        &self,
        world: &World,
        slot: u32,
        data: Vec<u8>,
        metadata: MetadataPairs,
    ) -> Result<SaveTask<()>, PersistenceError> {
        (self.write_save_async)(world, slot, data, metadata)
    }

    /// Start an asynchronous save read.
    pub fn read_save_async(
        &self,
        world: &World,
        slot: u32,
    ) -> Result<SaveTask<Option<SaveDocument>>, PersistenceError> {
        (self.read_save_async)(world, slot)
    }

    /// Start an asynchronous slot listing.
    pub fn list_slots_async(&self, world: &World) -> Result<SaveTask<Vec<SaveSlotInfo>>, PersistenceError> {
        (self.list_slots_async)(world)
    }

    /// Start an asynchronous slot existence check.
    pub fn exists_async(&self, world: &World, slot: u32) -> Result<SaveTask<bool>, PersistenceError> {
        (self.exists_async)(world, slot)
    }

    /// Start an asynchronous slot deletion.
    pub fn delete_slot_async(&self, world: &World, slot: u32) -> Result<SaveTask<()>, PersistenceError> {
        (self.delete_slot_async)(world, slot)
    }

    /// Write `data` as the options document for `type_id`.
    pub fn save_options(&self, world: &World, type_id: u64, data: &[u8]) -> Result<(), PersistenceError> {
        (self.save_options)(world, type_id, data)
    }

    /// Put the options document for `type_id` into `out`, answering whether
    /// there was one. `Ok(false)` leaves `out` untouched.
    pub fn load_options(&self, world: &World, type_id: u64, out: &mut Vec<u8>) -> Result<bool, PersistenceError> {
        (self.load_options)(world, type_id, out)
    }

    /// Delete the options document for `type_id`.
    pub fn reset_options(&self, world: &World, type_id: u64) -> Result<(), PersistenceError> {
        (self.reset_options)(world, type_id)
    }

    /// Register a raw options change listener.
    pub fn on_options_changed(
        &self,
        world: &World,
        type_id: u64,
        handler: RawOptionsChangedHandler,
    ) -> Result<OptionsChangedHandle, PersistenceError> {
        (self.on_options_changed)(world, type_id, handler)
    }

    /// Remove a previously registered raw options change listener.
    pub fn remove_options_changed(
        &self,
        world: &World,
        type_id: u64,
        handle: OptionsChangedHandle,
    ) -> Result<bool, PersistenceError> {
        (self.remove_options_changed)(world, type_id, handle)
    }

    /// Register an options type schema in the world's registry.
    pub fn register_options_schema(
        &self,
        world: &World,
        type_id: u64,
        schema: PersistenceTypeSchema,
    ) -> Result<(), PersistenceError> {
        (self.register_options_schema)(world, type_id, schema)
    }

    /// Register a save type schema in the world's registry.
    pub fn register_save_schema(&self, world: &World, schema: PersistenceTypeSchema) -> Result<(), PersistenceError> {
        (self.register_save_schema)(world, schema)
    }

    /// Replace `out` with all registered options schemas.
    pub fn get_options_schemas(
        &self,
        world: &World,
        out: &mut Vec<PersistenceTypeSchema>,
    ) -> Result<(), PersistenceError> {
        (self.get_options_schemas)(world, out)
    }

    /// Replace `out` with all registered save schemas.
    pub fn get_save_schemas(
        &self,
        world: &World,
        out: &mut Vec<PersistenceTypeSchema>,
    ) -> Result<(), PersistenceError> {
        (self.get_save_schemas)(world, out)
    }

    /// Run `f` with typed [`SaveSystem`], [`Options`], and [`PersistenceRegistry`]
    /// views bound to this seam over a standalone empty world.
    pub fn with_views<R>(self, f: impl FnOnce(SaveSystem<'_>, Options<'_>, PersistenceRegistry<'_>) -> R) -> R {
        let world = World::new();
        f(
            SaveSystem::new(self, &world),
            Options::new(self, &world),
            PersistenceRegistry::new(self, &world),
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
