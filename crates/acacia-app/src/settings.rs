use alloc::{boxed::Box, collections::BTreeMap, format, string::String, vec::Vec};
#[cfg(feature = "std")]
use std::io;

use acacia_binary::{BinaryError, Table, Value};
use acacia_core::AssetId;
use acacia_ecs::{Resource, World};
#[cfg(any(feature = "authoring", test))]
use serde::Serialize;

mod files;
mod load;
mod order;
pub use order::{SETTINGS_TABLE_ORDER_KEY, SettingsTableOrderError, settings_table_key_order};

#[cfg(any(feature = "authoring", test))]
pub use files::decode_authored_settings_table;
pub use files::{SettingsDecodeError, SettingsScope, decode_settings_table};
#[cfg(feature = "std")]
pub use files::{SettingsFile, SettingsScanError, scan_settings_dir};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use files::{is_authoring_only_settings, scan_authored_settings_dir};
pub use load::{
    PendingProjectSetting, PendingProjectSettings, ProjectSettingsClaims, RustProjectSettingsClaim, SettingsEntry,
    SettingsLoadReport, UnownedProjectSettings, finalize_project_settings, load_scoped_settings_entries,
    load_scoped_settings_tables, load_settings_tables, validate_project_settings_claims,
};
#[cfg(feature = "std")]
pub use load::{load_all_settings, load_all_settings_with_policy};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use load::{load_authored_runtime_settings, load_authored_runtime_settings_with_policy};

/// Field type used by the settings UI to select the appropriate widget.
#[cfg(any(feature = "authoring", test))]
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum SettingsFieldType {
    Float,
    Int,
    Bool,
    String,
    Vec2,
    Vec3,
    Enum,
    AssetRef {
        asset_type: Option<String>,
    },
    /// A list of values, each described by `element`, edited one element at
    /// a time.
    List {
        element: Box<SettingsFieldDef>,
    },
    /// A table of named fields, such as one element of a list of records.
    Record {
        fields: Vec<SettingsFieldDef>,
    },
}

/// Numeric range constraint for a settings field.
#[cfg(any(feature = "authoring", test))]
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SettingsRange {
    pub min: f64,
    pub max: f64,
}

/// Description of a single settings field for the editor UI.
#[cfg(any(feature = "authoring", test))]
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SettingsFieldDef {
    pub key: String,
    pub label: String,
    #[serde(rename = "type")]
    pub field_type: SettingsFieldType,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<SettingsRange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variants: Option<Vec<String>>,
}

/// A group of related settings fields.
#[cfg(any(feature = "authoring", test))]
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SettingsSection {
    pub title: String,
    pub fields: Vec<SettingsFieldDef>,
}

/// Full schema for a settings category.
#[cfg(any(feature = "authoring", test))]
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct SettingsSchema {
    pub sections: Vec<SettingsSection>,
}

/// Errors that can occur when loading or saving settings.
#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    #[error("value conversion error: {0}")]
    Value(#[from] acacia_binary::ValueError),
    #[error("missing field: {0}")]
    MissingField(String),
    #[error("invalid value for '{field}': {message}")]
    InvalidValue { field: String, message: String },
    #[error("settings provider with key '{0}' already registered")]
    DuplicateKey(&'static str),
    #[cfg(feature = "std")]
    #[error("I/O error: {0}")]
    IO(#[from] io::Error),
}

pub type PreparedSettingsApply = Box<dyn FnOnce(&mut World)>;

/// Key under which a settings file names the C# class that reads it.
pub const SETTINGS_TYPE_KEY: &str = "type";

/// Remove the C# class name a settings file holds beside its fields. A file
/// may leave the name out; one that is there must be `type_name`.
pub fn take_settings_type(table: &mut Table, type_name: Option<&str>) -> Result<(), SettingsError> {
    let invalid = |message: String| SettingsError::InvalidValue {
        field: String::from(SETTINGS_TYPE_KEY),
        message,
    };
    let Some(found) = table.remove(SETTINGS_TYPE_KEY) else {
        return Ok(());
    };
    let Value::String(found) = found else {
        return Err(invalid(String::from("expected a string")));
    };
    match type_name {
        Some(expected) if found == expected => Ok(()),
        Some(expected) => Err(invalid(format!("expected '{expected}', found '{found}'"))),
        None => Err(invalid(format!("no C# class reads these settings, found '{found}'"))),
    }
}

/// Remove the `type` key a script-owned settings file holds beside its fields.
/// A file may omit `type`; if present it must be a string naming one of the
/// registered C# or Rust types in `allowed_types` that claim this key.
pub fn take_script_settings_type(table: &mut Table, allowed_types: &[&str]) -> Result<(), SettingsError> {
    let invalid = |message: String| SettingsError::InvalidValue {
        field: String::from(SETTINGS_TYPE_KEY),
        message,
    };
    let Some(found) = table.remove(SETTINGS_TYPE_KEY) else {
        return Ok(());
    };
    let Value::String(found) = found else {
        return Err(invalid(String::from("expected a string")));
    };
    if allowed_types.iter().any(|allowed| *allowed == found) {
        return Ok(());
    }
    let mut expected = Vec::new();
    for allowed in allowed_types {
        if !expected.contains(allowed) {
            expected.push(*allowed);
        }
    }
    let expected_desc = match expected.as_slice() {
        [] => String::from("no script type"),
        [only] => format!("'{only}'"),
        many => many
            .iter()
            .map(|name| format!("'{name}'"))
            .collect::<Vec<_>>()
            .join(" or "),
    };
    Err(invalid(format!("expected {expected_desc}, found '{found}'")))
}

/// Trait implemented by subsystem config structs to participate in the unified
/// settings load/save pipeline.
pub trait SettingsProvider: Resource + Default + Sized {
    /// Stable settings key, e.g. `"physics3d"` -> `settings://physics3d`.
    const KEY: &'static str;

    /// Physical project settings scope. Most providers are project-wide.
    const SCOPE: SettingsScope = SettingsScope::Project;

    /// The C# class that reads the same file, which the file names under
    /// `type`. `None` for settings C# does not read.
    const TYPE_NAME: Option<&'static str>;

    /// Deserialize the settings' own fields.
    fn from_value_table(table: &Table) -> Result<Self, SettingsError>;

    /// Deserialize the whole table of a `.acaciadata` settings file: the
    /// fields, the C# class name and the authored key order.
    fn from_settings_table(table: &Table) -> Result<Self, SettingsError> {
        let mut fields = table.clone();
        take_settings_type(&mut fields, Self::TYPE_NAME)?;
        fields.remove(SETTINGS_TABLE_ORDER_KEY);
        Self::from_value_table(&fields)
    }

    fn prepare_apply(self, _world: &World) -> Result<PreparedSettingsApply, SettingsError> {
        Ok(Box::new(move |world| {
            world.insert_resource(self);
        }))
    }
}

#[cfg(any(feature = "authoring", test))]
pub trait AuthoringSettingsProvider: SettingsProvider {
    const DISPLAY_NAME: &'static str;

    fn to_value_table(&self) -> Result<Table, SettingsError>;

    fn has_companion() -> bool {
        false
    }

    fn schema() -> SettingsSchema {
        SettingsSchema::default()
    }
}

/// Type-erased descriptor for a registered settings type. Stores monomorphized
/// function pointers so the registry can load/save without knowing the concrete type.
pub struct SettingsDescriptor {
    pub scope: SettingsScope,
    pub key: &'static str,
    pub type_name: Option<&'static str>,
    pub prepare_fn: fn(&World, &Table) -> Result<PreparedSettingsApply, SettingsError>,
}

/// Registry of all settings types. Inserted as a resource into the World.
#[derive(Default)]
pub struct SettingsRegistry {
    pub descriptors: Vec<SettingsDescriptor>,
}

impl Resource for SettingsRegistry {}

impl SettingsRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a settings type. Duplicate keys are a composition error.
    pub fn register<T: SettingsProvider>(&mut self) {
        self.try_register::<T>().unwrap_or_else(|error| panic!("{error}"));
    }

    /// Register a settings type, returning an error if the key already exists.
    pub fn try_register<T: SettingsProvider>(&mut self) -> Result<(), SettingsError> {
        if self.descriptors.iter().any(|descriptor| descriptor.key == T::KEY) {
            return Err(SettingsError::DuplicateKey(T::KEY));
        }

        self.descriptors.push(SettingsDescriptor {
            scope: T::SCOPE,
            key: T::KEY,
            type_name: T::TYPE_NAME,
            prepare_fn: |world, table| {
                let config = T::from_settings_table(table)?;
                config.prepare_apply(world)
            },
        });
        Ok(())
    }

    /// Find a descriptor by key.
    pub fn get(&self, key: &str) -> Option<&SettingsDescriptor> {
        self.descriptors.iter().find(|descriptor| descriptor.key == key)
    }
}

/// Derive the stable asset ID for a project setting key.
pub fn settings_asset_id(key: &str) -> String {
    format!("settings://{key}")
}

/// Encoded settings tables loaded into the world, keyed by the bytes of
/// `AssetId::from_stable_name("settings://{key}")`.
///
/// Populated by the settings loader alongside native `SettingsProvider`
/// resources and read-only during gameplay frames, so Rust `ProjectSettings::get`
/// reads staged settings without depending on the managed scripting bridge.
#[derive(Clone, Debug, Default)]
pub struct ProjectSettingsTables {
    tables: BTreeMap<[u8; 16], Vec<u8>>,
}

impl Resource for ProjectSettingsTables {}

impl ProjectSettingsTables {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, id: AssetId) -> Option<&[u8]> {
        self.tables.get(id.value().as_bytes()).map(Vec::as_slice)
    }

    pub fn insert_bytes(&mut self, id: AssetId, bytes: Vec<u8>) {
        self.tables.insert(*id.value().as_bytes(), bytes);
    }

    pub fn remove(&mut self, id: AssetId) -> Option<Vec<u8>> {
        self.tables.remove(id.value().as_bytes())
    }

    pub fn insert_table(&mut self, key: &str, table: &Table) -> Result<(), BinaryError> {
        let id = AssetId::from_stable_name(&settings_asset_id(key));
        let bytes = encode_settings_table(table)?;
        self.insert_bytes(id, bytes);
        Ok(())
    }
}

pub(crate) fn encode_settings_table(table: &Table) -> Result<Vec<u8>, BinaryError> {
    let mut fields = table.clone();
    fields.remove(SETTINGS_TYPE_KEY);
    fields.remove(SETTINGS_TABLE_ORDER_KEY);
    acacia_binary::binary_value::encode_table(&fields)
}

#[cfg(all(test, feature = "std"))]
pub(crate) fn bake_settings_fixture(source: &str) -> Vec<u8> {
    let table = decode_authored_settings_table(source.as_bytes()).expect("settings fixture must parse");
    acacia_binary::binary_value::encode(&Value::Table(table)).expect("settings fixture must encode")
}

#[cfg(test)]
#[path = "tests/settings/mod.rs"]
mod tests;
