use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock};

use acacia_core::{
    OptionsChangedHandle, PersistenceError, PersistenceFieldSchema, PersistenceTypeSchema, RawAutoSaveConfig,
    SaveDocument, SaveSlotInfo, SaveStorageStatus, SaveTask,
};
use acacia_script_host::{ctx::PersistenceSeam, ctx::PersistenceStore, ctx::RawOptionsChangedHandler};
use acacia_script_rs::script::{options, serializable};
use acacia_tree::TreeObject;

use crate::{OptionsProjectSettings, OptionsSection, SaveBrowser, SaveBrowserEntry};

#[options]
#[serializable(name = "EditorTest.AudioOptions", rename_all = "camelCase")]
#[derive(Clone, Debug, PartialEq)]
struct EditorAudioOptions {
    master_volume: f32,
    quality: String,
}

impl Default for EditorAudioOptions {
    fn default() -> Self {
        Self {
            master_volume: 1.0,
            quality: "high".to_owned(),
        }
    }
}

#[serializable(name = "EditorTest.CampaignSave")]
#[derive(Clone, Debug, Default, PartialEq)]
struct CampaignSave {
    level: String,
    score: i32,
}

/// The result of a task the mock store finished as it started it.
fn finished<T: Send + 'static>(task: SaveTask<T>) -> Result<T, PersistenceError> {
    match task.try_take() {
        Ok(result) => result,
        Err(_) => panic!("the mock store finishes every task as it starts it"),
    }
}

#[derive(Default)]
struct MockStore {
    slots: BTreeMap<u32, SaveDocument>,
    options: BTreeMap<u64, Vec<u8>>,
    options_schemas: BTreeMap<String, PersistenceTypeSchema>,
    save_schemas: BTreeMap<String, PersistenceTypeSchema>,
}

fn mock_store() -> &'static Mutex<MockStore> {
    static STORE: OnceLock<Mutex<MockStore>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(MockStore::default()))
}

/// The persistence store scripts reach in these tests: every call goes to
/// the one [`MockStore`] and finishes as it starts.
struct MockHandle;

fn document(data: Vec<u8>, metadata: BTreeMap<String, String>) -> SaveDocument {
    SaveDocument {
        schema_version: 0,
        timestamp_unix_seconds: 1_700_000_000,
        metadata,
        data,
    }
}

impl PersistenceStore for MockHandle {
    fn write_save(&self, slot: u32, data: Vec<u8>, metadata: BTreeMap<String, String>) -> Result<(), PersistenceError> {
        mock_store()
            .lock()
            .unwrap()
            .slots
            .insert(slot, document(data, metadata));
        Ok(())
    }

    fn read_save(&self, slot: u32) -> Result<Option<SaveDocument>, PersistenceError> {
        Ok(mock_store().lock().unwrap().slots.get(&slot).cloned())
    }

    fn save_exists(&self, slot: u32) -> Result<bool, PersistenceError> {
        Ok(mock_store().lock().unwrap().slots.contains_key(&slot))
    }

    fn delete_slot(&self, slot: u32) -> Result<(), PersistenceError> {
        mock_store().lock().unwrap().slots.remove(&slot);
        Ok(())
    }

    fn list_slots(&self) -> Result<Vec<SaveSlotInfo>, PersistenceError> {
        Ok(mock_store()
            .lock()
            .unwrap()
            .slots
            .iter()
            .map(|(&slot_index, doc)| SaveSlotInfo {
                slot_index,
                schema_version: doc.schema_version,
                timestamp: doc.timestamp_unix_seconds,
                playtime_seconds: None,
                thumbnail_path: None,
                custom_metadata: doc.metadata.clone(),
            })
            .collect())
    }

    fn get_storage_status(&self) -> SaveStorageStatus {
        SaveStorageStatus::available()
    }

    fn configure_auto_save(&self, _: Option<RawAutoSaveConfig>) -> Result<(), PersistenceError> {
        Ok(())
    }

    fn write_save_async(
        &self,
        slot: u32,
        data: Vec<u8>,
        metadata: BTreeMap<String, String>,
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
        mock_store().lock().unwrap().options.insert(type_id, data);
        Ok(SaveTask::ready(Ok(())))
    }

    fn load_options(&self, type_id: u64) -> Result<Option<Vec<u8>>, PersistenceError> {
        Ok(mock_store().lock().unwrap().options.get(&type_id).cloned())
    }

    fn on_options_changed(&self, _: u64, _: RawOptionsChangedHandler) -> OptionsChangedHandle {
        OptionsChangedHandle::new(1)
    }

    fn remove_options_changed(&self, _: u64, _: OptionsChangedHandle) -> bool {
        false
    }

    fn register_options_schema(&self, _: u64, schema: PersistenceTypeSchema) -> Result<(), PersistenceError> {
        mock_store()
            .lock()
            .unwrap()
            .options_schemas
            .insert(schema.name.clone(), schema);
        Ok(())
    }

    fn register_save_schema(&self, schema: PersistenceTypeSchema) -> Result<(), PersistenceError> {
        mock_store()
            .lock()
            .unwrap()
            .save_schemas
            .insert(schema.name.clone(), schema);
        Ok(())
    }

    fn get_options_schemas(&self) -> Vec<PersistenceTypeSchema> {
        mock_store().lock().unwrap().options_schemas.values().cloned().collect()
    }

    fn get_save_schemas(&self) -> Vec<PersistenceTypeSchema> {
        mock_store().lock().unwrap().save_schemas.values().cloned().collect()
    }
}

fn mock_seam() -> PersistenceSeam {
    PersistenceSeam::new(|_| Ok(Arc::new(MockHandle)))
}

#[test]
fn options_project_settings_and_save_browser_mirror_managed_editor_facade() {
    *mock_store().lock().unwrap() = MockStore::default();
    let seam = mock_seam();

    seam.with_views(|saves, options, registry| {
        let options_schema = PersistenceTypeSchema::new(
            EditorAudioOptions::NAME,
            EditorAudioOptions::SIMPLE_NAME,
            Some(EditorAudioOptions::TYPE_ID),
            vec![
                PersistenceFieldSchema::new("masterVolume", "f32"),
                PersistenceFieldSchema::new("quality", "String"),
            ],
        );
        registry
            .register_options::<EditorAudioOptions>(EditorAudioOptions::TYPE_ID, options_schema.clone())
            .unwrap();

        let sections = OptionsProjectSettings::get_sections(&registry).unwrap();
        assert_eq!(sections, vec![OptionsSection::new(options_schema, true)]);

        let mut edited = EditorAudioOptions {
            master_volume: 0.35,
            quality: "low".to_owned(),
        };
        assert_eq!(
            OptionsProjectSettings::get::<EditorAudioOptions>(&options).unwrap(),
            EditorAudioOptions::default()
        );
        finished(OptionsProjectSettings::save(&options, &mut edited).unwrap()).unwrap();
        assert_eq!(
            OptionsProjectSettings::get::<EditorAudioOptions>(&options).unwrap(),
            edited
        );

        finished(OptionsProjectSettings::reset_field::<EditorAudioOptions>(&options, "quality").unwrap()).unwrap();
        assert_eq!(
            OptionsProjectSettings::get::<EditorAudioOptions>(&options).unwrap(),
            EditorAudioOptions {
                master_volume: 0.35,
                quality: "high".to_owned(),
            }
        );

        finished(OptionsProjectSettings::reset::<EditorAudioOptions>(&options).unwrap()).unwrap();
        assert_eq!(
            OptionsProjectSettings::get::<EditorAudioOptions>(&options).unwrap(),
            EditorAudioOptions::default()
        );

        saves.register::<CampaignSave>().unwrap();
        let save_types = SaveBrowser::get_save_types(&registry).unwrap();
        assert_eq!(save_types.len(), 1);
        assert_eq!(save_types[0].name, CampaignSave::NAME);

        let mut meta = acacia_script_rs::script::SaveMetadata::default();
        meta.insert("chapter", "1");
        let mut save0 = CampaignSave {
            level: "castle".to_owned(),
            score: 500,
        };
        let mut save1 = CampaignSave {
            level: "plains".to_owned(),
            score: 10,
        };
        saves.write(0, &mut save0, Some(&meta)).unwrap();
        saves.write(1, &mut save1, None).unwrap();

        let entries = finished(SaveBrowser::list_slots_async(&saves).unwrap()).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].slot.slot_index, 0);
        assert!(entries[0].has_metadata);
        assert_eq!(entries[1].slot.slot_index, 1);
        assert!(!entries[1].has_metadata);
        assert_eq!(entries[0], SaveBrowserEntry::new(entries[0].slot.clone(), true));

        let inspected = finished(SaveBrowser::inspect_async::<CampaignSave>(&saves, 0).unwrap()).unwrap();
        assert!(inspected.exists);
        assert_eq!(inspected.data, Some(save0));

        finished(SaveBrowser::delete_slot_async(&saves, 0).unwrap()).unwrap();
        let remaining = finished(SaveBrowser::list_slots_async(&saves).unwrap()).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].slot.slot_index, 1);
    });
}
