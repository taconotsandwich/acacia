use std::sync::Condvar;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use acacia_binary::Value;
use acacia_binary::binary_value::encode_table;
use acacia_core::PersistenceFieldSchema;
use acacia_tree::{Table, TreeError, TreeObject, TreeReader, TreeWriter};

use super::*;
use crate::worker::tests::{LONG, finished};
use crate::{PersistenceRegistry, SaveSystem};

mod golden;

#[derive(Clone, Debug, PartialEq)]
struct AudioOptions {
    master_volume: f64,
    quality: String,
}

impl Default for AudioOptions {
    fn default() -> Self {
        Self {
            master_volume: 1.0,
            quality: "high".to_owned(),
        }
    }
}

acacia_tree::object_codec!(AudioOptions);

impl TreeObject for AudioOptions {
    const NAME: &'static str = "Test.AudioOptions";
    const KEYS: &'static [&'static str] = &["masterVolume", "quality"];
    const FIELDS: &'static [(&'static str, &'static str)] = &[("masterVolume", "f64"), ("quality", "String")];

    fn write_fields(&mut self, _writer: &mut TreeWriter) -> Result<Table, TreeError> {
        Ok(Table::from([
            ("masterVolume".to_owned(), Value::Float(self.master_volume)),
            ("quality".to_owned(), Value::String(self.quality.clone())),
        ]))
    }

    fn read_fields(&mut self, reader: &mut TreeReader, table: &Table) -> Result<(), TreeError> {
        let mut found = 0;
        if let Some(value) = table.get("masterVolume") {
            found += 1;
            let Value::Float(volume) = value else {
                return Err(TreeError::at_path("masterVolume", "expected float."));
            };
            self.master_volume = *volume;
        }
        if let Some(value) = table.get("quality") {
            found += 1;
            let Value::String(quality) = value else {
                return Err(TreeError::at_path("quality", "expected string."));
            };
            self.quality = quality.clone();
        }
        reader.end_table(table, found, Self::KEYS)
    }
}

fn options(value: &str) -> Vec<u8> {
    encode_table(&BTreeMap::from([(
        "quality".to_owned(),
        Value::String(value.to_owned()),
    )]))
    .unwrap()
}

/// An in-memory disk the test keeps a handle on. It counts writes, holds
/// each write while it is shut, and fails writes while it is failing.
#[derive(Default)]
struct Disk {
    files: Mutex<BTreeMap<String, Vec<u8>>>,
    writes: AtomicUsize,
    failing: AtomicBool,
    gate: Mutex<GateState>,
    gate_changed: Condvar,
}

#[derive(Default)]
struct GateState {
    shut: bool,
    held: usize,
}

impl Disk {
    fn holding(bytes: &[u8]) -> Arc<Self> {
        let disk = Arc::new(Self::default());
        disk.files
            .lock()
            .unwrap()
            .insert(OPTIONS_KEY.to_owned(), bytes.to_vec());
        disk
    }

    fn store(self: &Arc<Self>) -> SaveSystem {
        SaveSystem::new(DiskBackend(self.clone()), 1)
    }

    fn into_store(self) -> SaveSystem {
        Arc::new(self).store()
    }

    fn shut(&self) {
        self.gate.lock().unwrap().shut = true;
    }

    fn open(&self) {
        self.gate.lock().unwrap().shut = false;
        self.gate_changed.notify_all();
    }

    /// Wait until a write is held at the shut gate.
    fn wait_for_a_held_write(&self) {
        let mut gate = self.gate.lock().unwrap();
        while gate.held == 0 {
            gate = self.gate_changed.wait(gate).unwrap();
        }
    }

    fn writes(&self) -> usize {
        self.writes.load(Ordering::SeqCst)
    }

    /// The options each type holds in the document on disk.
    fn stored(&self) -> BTreeMap<u64, Vec<u8>> {
        let files = self.files.lock().unwrap();
        let Some(bytes) = files.get(OPTIONS_KEY) else {
            return BTreeMap::new();
        };
        decode_document(bytes)
            .unwrap()
            .types
            .into_iter()
            .map(|(type_id, entry)| (type_id, entry.data))
            .collect()
    }
}

struct DiskBackend(Arc<Disk>);

impl PersistenceBackend for DiskBackend {
    fn read(&self, key: &str) -> Result<Option<Vec<u8>>, PersistenceError> {
        Ok(self.0.files.lock().unwrap().get(key).cloned())
    }

    fn write(&self, key: &str, data: &[u8]) -> Result<(), PersistenceError> {
        let mut gate = self.0.gate.lock().unwrap();
        gate.held += 1;
        self.0.gate_changed.notify_all();
        while gate.shut {
            gate = self.0.gate_changed.wait(gate).unwrap();
        }
        gate.held -= 1;
        drop(gate);
        self.0.writes.fetch_add(1, Ordering::SeqCst);
        if self.0.failing.load(Ordering::SeqCst) {
            return Err(PersistenceError::IO("the disk is full".to_owned()));
        }
        self.0.files.lock().unwrap().insert(key.to_owned(), data.to_vec());
        Ok(())
    }

    fn delete(&self, key: &str) -> Result<(), PersistenceError> {
        self.0.files.lock().unwrap().remove(key);
        Ok(())
    }

    fn list_keys(&self, prefix: &str) -> Result<Vec<String>, PersistenceError> {
        Ok(self
            .0
            .files
            .lock()
            .unwrap()
            .keys()
            .filter(|key| key.starts_with(prefix))
            .cloned()
            .collect())
    }
}

#[test]
fn options_round_trip_through_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let store = SaveSystem::filesystem(dir.path(), 10);
    let saved = store.options().save_raw(123, options("high")).unwrap();
    store.flush(LONG).unwrap();
    finished(saved).unwrap();

    let reopened = SaveSystem::filesystem(dir.path(), 10).options();
    assert_eq!(reopened.load_raw(123).unwrap(), Some(options("high")));
    assert_eq!(reopened.load_raw(124).unwrap(), None);
}

#[test]
fn every_options_call_of_a_store_shares_one_cache() {
    let store = Disk::default().into_store();
    drop(store.options().save_raw(1, options("low")).unwrap());
    drop(store.clone().options().save_raw(2, options("ultra")).unwrap());

    assert_eq!(store.options().load_raw(1).unwrap(), Some(options("low")));
    assert_eq!(store.options().load_raw(2).unwrap(), Some(options("ultra")));
}

#[test]
fn a_type_never_saved_reads_as_its_default_and_nothing_is_written() {
    let disk = Arc::new(Disk::default());
    let store = disk.store();
    assert_eq!(store.options().get::<AudioOptions>().unwrap(), AudioOptions::default());
    assert_eq!(store.options().load_raw(AudioOptions::TYPE_ID).unwrap(), None);

    store.flush(LONG).unwrap();
    assert_eq!(disk.writes(), 0);
}

#[test]
fn a_save_reads_back_at_once_while_its_write_waits() {
    let disk = Arc::new(Disk::default());
    let store = disk.store();
    disk.shut();
    let mut edited = AudioOptions {
        master_volume: 0.4,
        quality: "low".to_owned(),
    };
    let saved = store.options().save(&mut edited).unwrap();
    assert_eq!(store.options().get::<AudioOptions>().unwrap(), edited);
    assert!(!saved.is_done());

    disk.open();
    store.flush(LONG).unwrap();
    finished(saved).unwrap();
    assert_eq!(
        disk.stored(),
        BTreeMap::from([(AudioOptions::TYPE_ID, acacia_tree::write(&mut edited).unwrap())])
    );
}

#[test]
fn the_saves_made_while_a_write_runs_share_the_next_write() {
    let disk = Arc::new(Disk::default());
    let store = disk.store();
    let options_store = store.options();
    disk.shut();
    let first = options_store.save_raw(1, options("a")).unwrap();
    disk.wait_for_a_held_write();
    let later = [
        options_store.save_raw(1, options("b")).unwrap(),
        options_store.save_raw(2, options("c")).unwrap(),
        options_store.save_raw(1, options("d")).unwrap(),
    ];

    disk.open();
    store.flush(LONG).unwrap();
    assert_eq!(disk.writes(), 2);
    finished(first).unwrap();
    for task in later {
        finished(task).unwrap();
    }
    assert_eq!(disk.stored(), BTreeMap::from([(1, options("d")), (2, options("c"))]));
}

#[test]
fn a_failed_write_fails_its_saves_and_the_next_write_carries_them() {
    let disk = Arc::new(Disk::default());
    let store = disk.store();
    let options_store = store.options();
    disk.failing.store(true, Ordering::SeqCst);
    disk.shut();
    let first = options_store.save_raw(1, options("a")).unwrap();
    disk.wait_for_a_held_write();
    let second = options_store.save_raw(2, options("b")).unwrap();
    let third = options_store.save_raw(3, options("c")).unwrap();
    disk.open();
    store.flush(LONG).unwrap();

    let full = PersistenceError::IO("the disk is full".to_owned());
    for task in [first, second, third] {
        assert_eq!(finished(task), Err(full.clone()));
    }
    assert_eq!(store.take_failed_writes(), vec![full.clone(), full]);
    assert_eq!(options_store.load_raw(1).unwrap(), Some(options("a")));
    assert_eq!(disk.stored(), BTreeMap::new());

    disk.failing.store(false, Ordering::SeqCst);
    let fourth = options_store.save_raw(4, options("d")).unwrap();
    store.flush(LONG).unwrap();
    finished(fourth).unwrap();
    assert_eq!(
        disk.stored(),
        BTreeMap::from([
            (1, options("a")),
            (2, options("b")),
            (3, options("c")),
            (4, options("d")),
        ])
    );
}

#[test]
fn a_write_keeps_the_types_another_store_saved_since_the_load() {
    let disk = Arc::new(Disk::default());
    let ours = disk.store();
    let theirs = disk.store();
    drop(theirs.options().save_raw(2, options("theirs")).unwrap());
    theirs.flush(LONG).unwrap();

    drop(ours.options().save_raw(1, options("ours")).unwrap());
    ours.flush(LONG).unwrap();
    assert_eq!(
        disk.stored(),
        BTreeMap::from([(1, options("ours")), (2, options("theirs"))])
    );
    assert_eq!(ours.options().load_raw(2).unwrap(), None);
}

#[test]
fn a_document_that_cannot_be_read_fails_every_read_and_save() {
    let mut trailing = encode_document(&OptionsDocument::default()).unwrap();
    trailing.push(0);
    for bytes in [&b"[types.1]\nquality = 'high'\n"[..], trailing.as_slice()] {
        let disk = Disk::holding(bytes);
        let store = disk.store();
        let options_store = store.options();
        assert!(matches!(
            options_store.load_raw(1),
            Err(PersistenceError::InvalidData(_))
        ));
        assert!(matches!(
            options_store.get::<AudioOptions>(),
            Err(PersistenceError::InvalidData(_))
        ));
        assert!(matches!(
            options_store.save_raw(1, options("low")),
            Err(PersistenceError::InvalidData(_))
        ));

        store.flush(LONG).unwrap();
        assert_eq!(disk.writes(), 0);
        assert_eq!(disk.files.lock().unwrap()[OPTIONS_KEY], bytes);
    }
}

#[test]
fn typed_options_get_save_reset_and_reset_field() {
    let disk = Arc::new(Disk::default());
    let store = disk.store();
    let opts = store.options();

    let mut edited = AudioOptions {
        master_volume: 0.4,
        quality: "low".to_owned(),
    };
    drop(opts.save(&mut edited).unwrap());
    assert_eq!(opts.get::<AudioOptions>().unwrap(), edited);

    let field_reset = opts.reset_field::<AudioOptions>("quality").unwrap();
    let mut after_field_reset = AudioOptions {
        master_volume: 0.4,
        quality: "high".to_owned(),
    };
    assert_eq!(opts.get::<AudioOptions>().unwrap(), after_field_reset);
    store.flush(LONG).unwrap();
    finished(field_reset).unwrap();
    assert_eq!(
        disk.stored()[&AudioOptions::TYPE_ID],
        acacia_tree::write(&mut after_field_reset).unwrap()
    );

    let err = opts.reset_field::<AudioOptions>("unknownField").err();
    assert!(matches!(err, Some(PersistenceError::InvalidArgument(_))));

    let reset = opts.reset::<AudioOptions>().unwrap();
    assert_eq!(opts.get::<AudioOptions>().unwrap(), AudioOptions::default());
    store.flush(LONG).unwrap();
    finished(reset).unwrap();
    assert_eq!(
        disk.stored()[&AudioOptions::TYPE_ID],
        acacia_tree::write(&mut AudioOptions::default()).unwrap()
    );
}

/// The volumes `opts` tells a handler of, as they come.
fn heard_volumes(opts: &Options) -> (OptionsChangedHandle, Arc<Mutex<Vec<f64>>>) {
    let heard = Arc::new(Mutex::new(Vec::new()));
    let hears = heard.clone();
    let handle = opts
        .on_changed::<AudioOptions>(move |value| hears.lock().unwrap().push(value.master_volume))
        .unwrap();
    (handle, heard)
}

fn volume(master_volume: f64) -> AudioOptions {
    AudioOptions {
        master_volume,
        ..AudioOptions::default()
    }
}

#[test]
fn handlers_hear_the_saves_of_a_frame_once_at_the_next_dispatch() {
    let opts = Disk::default().into_store().options();
    let (handle, heard) = heard_volumes(&opts);

    drop(opts.save(&mut volume(0.25)).unwrap());
    drop(opts.save(&mut volume(0.5)).unwrap());
    drop(opts.save_raw(7, options("another type")).unwrap());
    assert!(heard.lock().unwrap().is_empty());
    opts.dispatch_changes();
    opts.dispatch_changes();
    assert_eq!(*heard.lock().unwrap(), vec![0.5]);

    drop(opts.reset::<AudioOptions>().unwrap());
    opts.dispatch_changes();
    assert_eq!(*heard.lock().unwrap(), vec![0.5, 1.0]);

    drop(opts.save(&mut volume(0.75)).unwrap());
    assert!(opts.remove_on_changed(handle));
    assert!(!opts.remove_on_changed(handle));
    opts.dispatch_changes();
    assert_eq!(*heard.lock().unwrap(), vec![0.5, 1.0]);
}

#[test]
fn a_handler_may_save_and_unsubscribe_another() {
    let opts = Disk::default().into_store().options();
    let later = Arc::new(Mutex::new(None));
    let (removes, saves) = (later.clone(), opts.clone());
    opts.on_changed::<AudioOptions>(move |value| {
        if let Some(handle) = removes.lock().unwrap().take() {
            assert!(saves.remove_on_changed(handle));
            drop(saves.save(&mut volume(value.master_volume / 2.0)).unwrap());
        }
    })
    .unwrap();
    let (removed, unheard) = heard_volumes(&opts);
    let (_, heard) = heard_volumes(&opts);
    *later.lock().unwrap() = Some(removed);

    drop(opts.save(&mut volume(0.5)).unwrap());
    opts.dispatch_changes();
    opts.dispatch_changes();

    assert!(unheard.lock().unwrap().is_empty());
    assert_eq!(heard.lock().unwrap().last(), Some(&0.25));
    assert_eq!(opts.get::<AudioOptions>().unwrap(), volume(0.25));
}

#[test]
fn every_save_queues_a_change_for_the_managed_side() {
    let opts = Disk::default().into_store().options();
    drop(opts.save_raw(7, options("one")).unwrap());
    drop(opts.save_raw(8, options("two")).unwrap());
    drop(opts.save_raw(7, options("one again")).unwrap());

    assert_eq!(opts.drain_managed_changes(1), (vec![7, 8], false));
    assert_eq!(opts.drain_managed_changes(4), (vec![7, 8], true));
    assert_eq!(opts.drain_managed_changes(4), (Vec::new(), true));
}

#[test]
fn persistence_registry_tracks_sorted_options_and_save_schemas() {
    let registry = PersistenceRegistry::new();
    let schema = PersistenceRegistry::schema_for::<AudioOptions>(Some(AudioOptions::TYPE_ID));
    assert_eq!(schema.name, "Test.AudioOptions");
    assert_eq!(schema.display_name, "AudioOptions");
    assert_eq!(schema.options_type_id, Some(AudioOptions::TYPE_ID));
    assert_eq!(
        schema.fields,
        vec![
            PersistenceFieldSchema::new("masterVolume", "f64"),
            PersistenceFieldSchema::new("quality", "String"),
        ]
    );

    registry
        .register_options::<AudioOptions>(AudioOptions::TYPE_ID, schema.clone())
        .unwrap();
    assert_eq!(registry.get_options_schemas(), vec![schema.clone()]);
    assert_eq!(registry.get_save_schemas(), vec![schema]);
}
