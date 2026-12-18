//! Rust twins of `Acacia.Editor.Persistence` (`OptionsSection`,
//! `SaveBrowserEntry`, `OptionsProjectSettings`, `SaveBrowser`).

use acacia_core::{PersistenceTypeSchema, SaveSlotInfo};

#[cfg(feature = "plugin")]
use acacia_core::{PersistenceError, SaveReadResult, SaveTask};
#[cfg(feature = "plugin")]
use acacia_script_host::{ctx::Options, ctx::OptionsType, ctx::PersistenceRegistry, ctx::SaveSystem};
#[cfg(feature = "plugin")]
use acacia_tree::TreeObject;

/// One options section shown in Project Settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OptionsSection {
    /// The options type's registered schema.
    pub schema: PersistenceTypeSchema,
    /// Whether the options type is registered.
    pub is_registered: bool,
}

impl OptionsSection {
    /// Construct an options section entry.
    pub fn new(schema: PersistenceTypeSchema, is_registered: bool) -> Self {
        Self { schema, is_registered }
    }
}

/// One save slot entry shown in the editor Save Browser.
#[derive(Clone, Debug, PartialEq)]
pub struct SaveBrowserEntry {
    /// The save slot's summary metadata.
    pub slot: SaveSlotInfo,
    /// Whether the slot carries custom metadata entries.
    pub has_metadata: bool,
}

impl SaveBrowserEntry {
    /// Construct a save browser entry from a [`SaveSlotInfo`].
    pub fn new(slot: SaveSlotInfo, has_metadata: bool) -> Self {
        Self { slot, has_metadata }
    }
}

/// Editor facade for inspecting and editing registered options types,
/// mirroring C# `Acacia.Editor.Persistence.OptionsProjectSettings`.
#[cfg(feature = "plugin")]
pub struct OptionsProjectSettings;

#[cfg(feature = "plugin")]
impl OptionsProjectSettings {
    /// List every registered options type as a Project Settings section.
    pub fn get_sections(registry: &PersistenceRegistry<'_>) -> Result<Vec<OptionsSection>, PersistenceError> {
        let schemas = registry.get_options_schemas()?;
        Ok(schemas
            .into_iter()
            .map(|schema| OptionsSection::new(schema, true))
            .collect())
    }

    /// Read the current value of options type `T`, or its default when none
    /// is stored.
    pub fn get<T: OptionsType>(options: &Options<'_>) -> Result<T, PersistenceError> {
        options.get::<T>()
    }

    /// Persist `value` for options type `T`, returning the task of its write.
    pub fn save<T: OptionsType>(options: &Options<'_>, value: &mut T) -> Result<SaveTask<()>, PersistenceError> {
        options.save(value)
    }

    /// Reset all fields of options type `T` back to defaults, returning the
    /// task of the write.
    pub fn reset<T: OptionsType>(options: &Options<'_>) -> Result<SaveTask<()>, PersistenceError> {
        options.reset::<T>()
    }

    /// Reset one stored field of options type `T` back to its default,
    /// returning the task of the write (Rust twin of C#
    /// `Reset<T>(string fieldName)`).
    pub fn reset_field<T: OptionsType>(
        options: &Options<'_>,
        field_name: &str,
    ) -> Result<SaveTask<()>, PersistenceError> {
        options.reset_field::<T>(field_name)
    }
}

/// Editor facade for inspecting and managing save slots,
/// mirroring C# `Acacia.Editor.Persistence.SaveBrowser`.
#[cfg(feature = "plugin")]
pub struct SaveBrowser;

#[cfg(feature = "plugin")]
impl SaveBrowser {
    /// List every registered save type schema.
    pub fn get_save_types(registry: &PersistenceRegistry<'_>) -> Result<Vec<PersistenceTypeSchema>, PersistenceError> {
        registry.get_save_schemas()
    }

    /// Asynchronously list occupied save slots as [`SaveBrowserEntry`] records.
    pub fn list_slots_async(save_system: &SaveSystem<'_>) -> Result<SaveTask<Vec<SaveBrowserEntry>>, PersistenceError> {
        Ok(save_system.list_slots_async()?.map(|slots| {
            Ok(slots
                .into_iter()
                .map(|slot| {
                    let has_metadata = !slot.custom_metadata.is_empty();
                    SaveBrowserEntry::new(slot, has_metadata)
                })
                .collect())
        }))
    }

    /// Asynchronously read and decode save slot `slot_index` as `T`.
    pub fn inspect_async<T: TreeObject + Send + 'static>(
        save_system: &SaveSystem<'_>,
        slot_index: u32,
    ) -> Result<SaveTask<SaveReadResult<T>>, PersistenceError> {
        save_system.read_async::<T>(slot_index)
    }

    /// Asynchronously delete save slot `slot_index`.
    pub fn delete_slot_async(save_system: &SaveSystem<'_>, slot_index: u32) -> Result<SaveTask<()>, PersistenceError> {
        save_system.delete_slot_async(slot_index)
    }
}
