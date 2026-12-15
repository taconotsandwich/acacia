use std::sync::atomic::{AtomicUsize, Ordering};

use acacia_binary::Value;
use acacia_binary::binary_value::encode_table;
use acacia_core::PersistenceFieldSchema;
use acacia_tree::{Table, TreeError, TreeObject, TreeReader, TreeWriter};

use super::*;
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

    fn read_fields<'a>(
        &mut self,
        reader: &mut TreeReader<'a>,
        table: &'a Table,
        reserved: usize,
    ) -> Result<(), TreeError> {
        let mut found = reserved;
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
        reader.end_table(table, found, Self::KEYS, false)
    }
}

fn options(value: &str) -> Vec<u8> {
    encode_table(&BTreeMap::from([(
        "quality".to_owned(),
        Value::String(value.to_owned()),
    )]))
    .unwrap()
}

#[test]
fn options_round_trip_preserves_type_data() {
    let dir = tempfile::tempdir().unwrap();
    let opts = SaveSystem::filesystem(dir.path(), 10).options();

    opts.save_raw(123, options("high")).unwrap();
    let loaded = opts.load_raw(123).unwrap().unwrap();

    assert_eq!(loaded, options("high"));
}

#[test]
fn options_types_are_isolated() {
    let dir = tempfile::tempdir().unwrap();
    let opts = SaveSystem::filesystem(dir.path(), 10).options();

    opts.save_raw(1, options("low")).unwrap();
    opts.save_raw(2, options("ultra")).unwrap();

    assert_eq!(opts.load_raw(1).unwrap(), Some(options("low")));
    assert_eq!(opts.load_raw(2).unwrap(), Some(options("ultra")));
}

#[test]
fn reset_options_removes_only_requested_type() {
    let dir = tempfile::tempdir().unwrap();
    let opts = SaveSystem::filesystem(dir.path(), 10).options();

    opts.save_raw(1, options("low")).unwrap();
    opts.save_raw(2, options("ultra")).unwrap();

    opts.reset_raw(1).unwrap();

    assert!(opts.load_raw(1).unwrap().is_none());
    assert!(opts.load_raw(2).unwrap().is_some());
}

#[test]
fn options_reject_text_and_trailing_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let opts = SaveSystem::filesystem(dir.path(), 10).options();
    opts.backend()
        .write(OPTIONS_KEY, b"[types.1]\nquality = 'high'\n")
        .unwrap();
    assert!(matches!(opts.load_raw(1), Err(PersistenceError::InvalidData(_))));

    let mut encoded = encode_document(&OptionsDocument::default()).unwrap();
    encoded.push(0);
    opts.backend().write(OPTIONS_KEY, &encoded).unwrap();
    assert!(matches!(opts.load_raw(1), Err(PersistenceError::InvalidData(_))));
}

#[test]
fn typed_options_get_save_reset_and_reset_field() {
    let dir = tempfile::tempdir().unwrap();
    let opts = SaveSystem::filesystem(dir.path(), 10).options();

    assert_eq!(opts.get::<AudioOptions>().unwrap(), AudioOptions::default());

    let mut edited = AudioOptions {
        master_volume: 0.4,
        quality: "low".to_owned(),
    };
    opts.save(&mut edited).unwrap();
    assert_eq!(opts.get::<AudioOptions>().unwrap(), edited);

    let after_field_reset = opts.reset_field::<AudioOptions>("quality").unwrap();
    assert_eq!(
        after_field_reset,
        AudioOptions {
            master_volume: 0.4,
            quality: "high".to_owned(),
        }
    );
    assert_eq!(opts.get::<AudioOptions>().unwrap(), after_field_reset);

    let err = opts.reset_field::<AudioOptions>("unknownField").unwrap_err();
    assert!(matches!(err, PersistenceError::InvalidArgument(_)));

    let reset = opts.reset::<AudioOptions>().unwrap();
    assert_eq!(reset, AudioOptions::default());
    assert_eq!(opts.get::<AudioOptions>().unwrap(), AudioOptions::default());
}

#[test]
fn options_on_changed_notifies_synchronously_and_supports_reentrant_calls() {
    let dir = tempfile::tempdir().unwrap();
    let opts = SaveSystem::filesystem(dir.path(), 10).options();
    let observed = Arc::new(Mutex::new(Vec::<f64>::new()));
    let observed_clone = observed.clone();
    let opts_in_cb = opts.clone();
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_clone = calls.clone();

    let handle = opts
        .on_changed::<AudioOptions>(move |value| {
            observed_clone.lock().unwrap().push(value.master_volume);
            calls_clone.fetch_add(1, Ordering::Relaxed);
            let current = opts_in_cb.get::<AudioOptions>().unwrap();
            assert_eq!(current.master_volume, value.master_volume);
        })
        .unwrap();

    let mut edited = AudioOptions {
        master_volume: 0.25,
        quality: "medium".to_owned(),
    };
    opts.save(&mut edited).unwrap();
    opts.reset::<AudioOptions>().unwrap();

    assert_eq!(*observed.lock().unwrap(), vec![0.25, 1.0]);
    assert!(opts.remove_on_changed::<AudioOptions>(handle).unwrap());
    assert!(!opts.remove_on_changed::<AudioOptions>(handle).unwrap());

    edited.master_volume = 0.8;
    opts.save(&mut edited).unwrap();
    assert_eq!(calls.load(Ordering::Relaxed), 2);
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
