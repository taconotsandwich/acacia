//! The persistence handles a callback takes hold the store its seam finds,
//! not the world: they keep working after the callback and on other threads,
//! and a handle that found no store says why on every call.

#[cfg(not(feature = "std"))]
use crate::test_prelude::*;
use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::thread;

use acacia_core::Resource;
use acacia_ecs::{Entity, World, WorldAccess};
use acacia_tree::{Table, TreeError, TreeObject, TreeReader, TreeWriter};

use crate::ctx::{
    AutoSaveConfig, MetadataPairs, OptionsChangedHandle, OptionsType, PersistenceError, PersistenceFieldSchema,
    PersistenceSeam, PersistenceStore, PersistenceTypeSchema, RawAutoSaveConfig, RawOptionsChangedHandler,
    SaveDocument, SaveMetadata, SaveReadResult, SaveSlotInfo, SaveStorageStatus, SaveTask, ScriptCtx, ScriptSeams,
};

/// An options and save type with one stored field.
#[derive(Debug, PartialEq)]
struct Volume {
    level: i64,
}

impl Default for Volume {
    fn default() -> Self {
        Self { level: 5 }
    }
}

acacia_tree::object_codec!(Volume);

impl TreeObject for Volume {
    const NAME: &'static str = "Game.Settings.Volume";
    const KEYS: &'static [&'static str] = &["level"];
    const FIELDS: &'static [(&'static str, &'static str)] = &[("level", "i64")];

    fn write_fields(&mut self, writer: &mut TreeWriter) -> Result<Table, TreeError> {
        let mut table = Table::new();
        writer.enter()?;
        writer.field(&mut table, "level", &mut self.level)?;
        writer.exit();
        Ok(table)
    }

    fn read_fields<'a>(
        &mut self,
        reader: &mut TreeReader<'a>,
        table: &'a Table,
        reserved: usize,
    ) -> Result<(), TreeError> {
        let Some(_) = reader.version(table, Self::VERSION)? else {
            return Ok(());
        };
        let mut found = reserved;
        reader.field(table, &mut found, "level", &[], &mut self.level)?;
        reader.end_table(table, found, Self::KEYS, reserved != 0)
    }
}

impl OptionsType for Volume {}

/// A store kept in memory. Its async operations finish as they start, and a
/// saved options type calls its listeners on the saving thread.
#[derive(Default)]
struct MemoryStore {
    slots: Mutex<BTreeMap<u32, SaveDocument>>,
    options: Mutex<BTreeMap<u64, Vec<u8>>>,
    listeners: Mutex<Vec<(u64, OptionsChangedHandle, RawOptionsChangedHandler)>>,
    next_handle: AtomicU64,
    options_schemas: Mutex<Vec<(u64, PersistenceTypeSchema)>>,
    save_schemas: Mutex<Vec<PersistenceTypeSchema>>,
    auto_save: Mutex<Option<RawAutoSaveConfig>>,
}

impl PersistenceStore for MemoryStore {
    fn write_save(&self, slot: u32, data: Vec<u8>, metadata: MetadataPairs) -> Result<(), PersistenceError> {
        let document = SaveDocument {
            schema_version: 1,
            timestamp_unix_seconds: 0,
            metadata,
            data,
        };
        self.slots.lock().unwrap().insert(slot, document);
        Ok(())
    }

    fn read_save(&self, slot: u32) -> Result<Option<SaveDocument>, PersistenceError> {
        Ok(self.slots.lock().unwrap().get(&slot).cloned())
    }

    fn save_exists(&self, slot: u32) -> Result<bool, PersistenceError> {
        Ok(self.slots.lock().unwrap().contains_key(&slot))
    }

    fn delete_slot(&self, slot: u32) -> Result<(), PersistenceError> {
        self.slots.lock().unwrap().remove(&slot);
        Ok(())
    }

    fn list_slots(&self) -> Result<Vec<SaveSlotInfo>, PersistenceError> {
        Ok(self
            .slots
            .lock()
            .unwrap()
            .iter()
            .map(|(&slot_index, document)| SaveSlotInfo {
                slot_index,
                schema_version: document.schema_version,
                timestamp: document.timestamp_unix_seconds,
                playtime_seconds: None,
                thumbnail_path: None,
                custom_metadata: document.metadata.clone(),
            })
            .collect())
    }

    fn get_storage_status(&self) -> SaveStorageStatus {
        SaveStorageStatus::available()
    }

    fn configure_auto_save(&self, config: Option<RawAutoSaveConfig>) -> Result<(), PersistenceError> {
        *self.auto_save.lock().unwrap() = config;
        Ok(())
    }

    fn write_save_async(
        &self,
        slot: u32,
        data: Vec<u8>,
        metadata: MetadataPairs,
    ) -> Result<SaveTask<()>, PersistenceError> {
        Ok(SaveTask::ready(self.write_save(slot, data, metadata)))
    }

    fn read_save_async(&self, slot: u32) -> Result<SaveTask<Option<SaveDocument>>, PersistenceError> {
        Ok(SaveTask::ready(self.read_save(slot)))
    }

    fn list_slots_async(&self) -> Result<SaveTask<Vec<SaveSlotInfo>>, PersistenceError> {
        Ok(SaveTask::ready(self.list_slots()))
    }

    fn exists_async(&self, slot: u32) -> Result<SaveTask<bool>, PersistenceError> {
        Ok(SaveTask::ready(self.save_exists(slot)))
    }

    fn delete_slot_async(&self, slot: u32) -> Result<SaveTask<()>, PersistenceError> {
        Ok(SaveTask::ready(self.delete_slot(slot)))
    }

    fn save_options(&self, type_id: u64, data: Vec<u8>) -> Result<SaveTask<()>, PersistenceError> {
        self.options.lock().unwrap().insert(type_id, data.clone());
        let listeners: Vec<RawOptionsChangedHandler> = self
            .listeners
            .lock()
            .unwrap()
            .iter()
            .filter(|(listened, _, _)| *listened == type_id)
            .map(|(_, _, handler)| handler.clone())
            .collect();
        for handler in listeners {
            handler(&data);
        }
        Ok(SaveTask::ready(Ok(())))
    }

    fn load_options(&self, type_id: u64) -> Result<Option<Vec<u8>>, PersistenceError> {
        Ok(self.options.lock().unwrap().get(&type_id).cloned())
    }

    fn on_options_changed(&self, type_id: u64, handler: RawOptionsChangedHandler) -> OptionsChangedHandle {
        let handle = OptionsChangedHandle::new(self.next_handle.fetch_add(1, Ordering::Relaxed) + 1);
        self.listeners.lock().unwrap().push((type_id, handle, handler));
        handle
    }

    fn remove_options_changed(&self, type_id: u64, handle: OptionsChangedHandle) -> bool {
        let mut listeners = self.listeners.lock().unwrap();
        let before = listeners.len();
        listeners.retain(|(listened, held, _)| (*listened, *held) != (type_id, handle));
        listeners.len() != before
    }

    fn register_options_schema(&self, type_id: u64, schema: PersistenceTypeSchema) -> Result<(), PersistenceError> {
        self.options_schemas.lock().unwrap().push((type_id, schema));
        Ok(())
    }

    fn register_save_schema(&self, schema: PersistenceTypeSchema) -> Result<(), PersistenceError> {
        self.save_schemas.lock().unwrap().push(schema);
        Ok(())
    }

    fn get_options_schemas(&self) -> Vec<PersistenceTypeSchema> {
        let schemas = self.options_schemas.lock().unwrap();
        schemas.iter().map(|(_, schema)| schema.clone()).collect()
    }

    fn get_save_schemas(&self) -> Vec<PersistenceTypeSchema> {
        self.save_schemas.lock().unwrap().clone()
    }
}

/// The world resource the test seam finds its store in, as the runtime's
/// seam finds the world's persistence resources.
struct HeldStore(Arc<MemoryStore>);

impl Resource for HeldStore {}

fn held_store(world: &World) -> Result<Arc<dyn PersistenceStore>, PersistenceError> {
    world
        .get_resource::<HeldStore>()
        .map(|held| held.0.clone() as Arc<dyn PersistenceStore>)
        .ok_or(PersistenceError::NotConfigured)
}

const HELD: PersistenceSeam = PersistenceSeam::new(held_store);

fn world_holding(store: &Arc<MemoryStore>) -> World {
    let mut world = World::new();
    world.insert_resource(HeldStore(store.clone()));
    world
}

/// Run `body` in a callback over `world` whose seams reach `persistence`.
fn in_callback<R>(world: &World, persistence: PersistenceSeam, body: impl FnOnce(&ScriptCtx<'_>) -> R) -> R {
    let seams = ScriptSeams::default().with_persistence(persistence);
    let ctx = ScriptCtx::new(
        Entity::new(1, 1),
        0.0,
        0.0,
        0.0,
        WorldAccess::from_shared(world),
        &seams,
    );
    body(&ctx)
}

fn finished<T: Send + 'static>(task: SaveTask<T>) -> Result<T, PersistenceError> {
    match task.try_take() {
        Ok(result) => result,
        Err(_) => panic!("the memory store finishes every task as it starts it"),
    }
}

fn volume_schema() -> PersistenceTypeSchema {
    PersistenceTypeSchema::new(
        Volume::NAME,
        "Volume",
        None,
        vec![PersistenceFieldSchema::new("level", "i64")],
    )
}

#[test]
fn a_save_system_from_a_callback_saves_and_reads_on_another_thread() {
    let store = Arc::new(MemoryStore::default());
    let world = world_holding(&store);
    let saves = in_callback(&world, HELD, |ctx| ctx.save_system());
    let metadata = SaveMetadata {
        custom: BTreeMap::from([("chapter".to_owned(), "2".to_owned())]),
        ..SaveMetadata::default()
    };

    thread::spawn(move || {
        assert!(saves.get_storage_status().is_available());
        saves.register::<Volume>().unwrap();
        saves.write(0, &mut Volume { level: 7 }, Some(&metadata)).unwrap();
        assert_eq!(
            saves.read::<Volume>(0),
            Ok(SaveReadResult::found(Volume { level: 7 }, 1))
        );
        assert_eq!(saves.read::<Volume>(3), Ok(SaveReadResult::missing()));
        assert_eq!(saves.read_or_default::<Volume>(3), Ok(Volume::default()));
        assert_eq!(saves.exists(0), Ok(true));
        let slots = saves.list_slots().unwrap();
        let [slot] = &slots[..] else {
            panic!("one slot: {slots:?}");
        };
        assert_eq!((slot.slot_index, &slot.custom_metadata), (0, &metadata.custom));
        saves.delete_slot(0).unwrap();
        assert_eq!(saves.exists(0), Ok(false));
    })
    .join()
    .unwrap();

    assert_eq!(*store.save_schemas.lock().unwrap(), vec![volume_schema()]);
}

#[test]
fn async_saves_from_another_thread_hand_back_their_tasks() {
    let store = Arc::new(MemoryStore::default());
    let world = world_holding(&store);
    let saves = in_callback(&world, HELD, |ctx| ctx.save_system());

    let tasks = thread::spawn(move || {
        finished(saves.write_async(1, &mut Volume { level: 9 }, None).unwrap()).unwrap();
        (
            saves.read_async::<Volume>(1).unwrap(),
            saves.read_or_default_async::<Volume>(2).unwrap(),
            saves.exists_async(1).unwrap(),
            saves.list_slots_async().unwrap(),
            saves.delete_slot_async(1).unwrap(),
            saves,
        )
    })
    .join()
    .unwrap();
    let (read, fallback, exists, slots, deleted, saves) = tasks;

    assert_eq!(finished(read), Ok(SaveReadResult::found(Volume { level: 9 }, 1)));
    assert_eq!(finished(fallback), Ok(Volume::default()));
    assert_eq!(finished(exists), Ok(true));
    assert_eq!(finished(slots).unwrap().len(), 1);
    finished(deleted).unwrap();
    assert_eq!(finished(saves.exists_async(1).unwrap()), Ok(false));
    let missing = finished(saves.read_async::<Volume>(1).unwrap());
    assert_eq!(missing, Ok(SaveReadResult::missing()));
}

#[test]
fn options_from_a_callback_save_on_another_thread_and_reach_the_next_callback() {
    let store = Arc::new(MemoryStore::default());
    let world = world_holding(&store);
    let options = in_callback(&world, HELD, |ctx| ctx.options());
    let observed = Arc::new(Mutex::new(Vec::new()));
    let seen = observed.clone();

    thread::spawn(move || {
        assert_eq!(options.get::<Volume>(), Ok(Volume::default()));
        let handle = options
            .on_changed::<Volume>(move |volume| seen.lock().unwrap().push(volume.level))
            .unwrap();
        finished(options.save(&mut Volume { level: 3 }).unwrap()).unwrap();
        assert_eq!(options.get::<Volume>(), Ok(Volume { level: 3 }));
        finished(options.reset_field::<Volume>("level").unwrap()).unwrap();
        finished(options.save(&mut Volume { level: 2 }).unwrap()).unwrap();
        finished(options.reset::<Volume>().unwrap()).unwrap();
        assert_eq!(options.remove_on_changed::<Volume>(handle), Ok(true));
        assert_eq!(options.remove_on_changed::<Volume>(handle), Ok(false));
        finished(options.save(&mut Volume { level: 8 }).unwrap()).unwrap();
    })
    .join()
    .unwrap();

    assert_eq!(*observed.lock().unwrap(), vec![3, 5, 2, 5]);
    in_callback(&world, HELD, |ctx| {
        assert_eq!(ctx.options().get::<Volume>(), Ok(Volume { level: 8 }));
    });
}

#[test]
fn a_registry_from_a_callback_registers_on_another_thread() {
    let store = Arc::new(MemoryStore::default());
    let world = world_holding(&store);
    let registry = in_callback(&world, HELD, |ctx| ctx.persistence_registry());

    thread::spawn(move || {
        registry
            .register_options::<Volume>(Volume::TYPE_ID, volume_schema())
            .unwrap();
        registry.register_save::<Volume>(volume_schema()).unwrap();
        assert_eq!(registry.get_options_schemas(), Ok(vec![volume_schema()]));
        assert_eq!(registry.get_save_schemas(), Ok(vec![volume_schema()]));
    })
    .join()
    .unwrap();

    let options_schemas = store.options_schemas.lock().unwrap();
    assert_eq!(*options_schemas, vec![(Volume::TYPE_ID, volume_schema())]);
}

#[test]
fn auto_save_configured_from_another_thread_reaches_the_store() {
    let store = Arc::new(MemoryStore::default());
    let world = world_holding(&store);
    let saves = in_callback(&world, HELD, |ctx| ctx.save_system());

    let mut config = AutoSaveConfig::new(2, || Volume { level: 4 });
    config.interval_seconds = 1.5;
    config.metadata_factory = Some(Box::new(|| {
        let mut metadata = SaveMetadata::default();
        metadata.insert("chapter", "4");
        Some(metadata)
    }));
    let configure = saves.clone();
    thread::spawn(move || configure.configure_auto_save(Some(config)).unwrap())
        .join()
        .unwrap();

    {
        let mut auto_save = store.auto_save.lock().unwrap();
        let active = auto_save.as_mut().expect("an auto-save");
        assert_eq!((active.slot_index, active.interval_seconds), (2, 1.5));
        let (bytes, pairs) = (active.payload_factory)().unwrap();
        let written: Volume = acacia_tree::read(&bytes, acacia_tree::LoadMode::Strict).unwrap();
        assert_eq!(written, Volume { level: 4 });
        assert_eq!(pairs, BTreeMap::from([("chapter".to_owned(), "4".to_owned())]));
    }
    assert_eq!(*store.save_schemas.lock().unwrap(), vec![volume_schema()]);

    saves.configure_auto_save::<Volume>(None).unwrap();
    assert!(store.auto_save.lock().unwrap().is_none());
}

/// The error `result` failed with.
fn why<T>(result: Result<T, PersistenceError>) -> PersistenceError {
    match result {
        Ok(_) => panic!("a handle without a store answered a call"),
        Err(error) => error,
    }
}

#[test]
fn handles_without_a_store_answer_every_call_with_why() {
    for (persistence, expected) in [
        (PersistenceSeam::unavailable(), PersistenceError::Unavailable),
        (HELD, PersistenceError::NotConfigured),
    ] {
        let world = World::new();
        let (saves, options, registry) = in_callback(&world, persistence, |ctx| {
            (ctx.save_system(), ctx.options(), ctx.persistence_registry())
        });

        let status = saves.get_storage_status();
        assert!(!status.is_available());
        assert_eq!(status.detail, expected.to_string());
        let answers = [
            why(saves.register::<Volume>()),
            why(saves.write(0, &mut Volume::default(), None)),
            why(saves.read::<Volume>(0)),
            why(saves.read_or_default::<Volume>(0)),
            why(saves.exists(0)),
            why(saves.delete_slot(0)),
            why(saves.list_slots()),
            why(saves.configure_auto_save::<Volume>(None)),
            why(saves.configure_auto_save(Some(AutoSaveConfig::new(0, Volume::default)))),
            why(saves.write_async(0, &mut Volume::default(), None)),
            why(saves.read_async::<Volume>(0)),
            why(saves.read_or_default_async::<Volume>(0)),
            why(saves.exists_async(0)),
            why(saves.list_slots_async()),
            why(saves.delete_slot_async(0)),
            why(options.get::<Volume>()),
            why(options.save(&mut Volume::default())),
            why(options.reset::<Volume>()),
            why(options.reset_field::<Volume>("level")),
            why(options.on_changed::<Volume>(|_| {})),
            why(options.remove_on_changed::<Volume>(OptionsChangedHandle::new(1))),
            why(registry.register_options::<Volume>(Volume::TYPE_ID, volume_schema())),
            why(registry.register_save::<Volume>(volume_schema())),
            why(registry.get_options_schemas()),
            why(registry.get_save_schemas()),
        ];
        for answer in answers {
            assert_eq!(answer, expected);
        }
    }
}

#[test]
fn with_views_hands_out_handles_on_the_store_the_seam_finds() {
    PersistenceSeam::unavailable().with_views(|saves, options, registry| {
        assert_eq!(saves.exists(0), Err(PersistenceError::Unavailable));
        assert_eq!(why(options.get::<Volume>()), PersistenceError::Unavailable);
        assert_eq!(why(registry.get_save_schemas()), PersistenceError::Unavailable);
    });
}
