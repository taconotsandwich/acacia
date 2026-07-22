use std::io;

use acacia_binary::Table;
#[cfg(test)]
use acacia_binary::Value;
use acacia_ecs::Resource;
use serde::Serialize;

mod files;
mod load;

#[cfg(any(feature = "authoring", test))]
pub use files::{decode_authored_settings_table, scan_authored_settings_dir};
pub use files::{decode_settings_table, scan_settings_dir, SettingsFile, SettingsScope};
#[cfg(any(feature = "authoring", test))]
pub use load::load_all_authored_settings;
pub use load::{
    load_all_settings, load_scoped_settings_tables, load_settings_tables, SettingsLoadReport,
};

/// Field type used by the settings UI to select the appropriate widget.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum SettingsFieldType {
    Float,
    Int,
    Bool,
    String,
    Vec2,
    Vec3,
    Enum,
    AssetRef { asset_type: Option<String> },
}

/// Numeric range constraint for a settings field.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SettingsRange {
    pub min: f64,
    pub max: f64,
}

/// Description of a single settings field for the editor UI.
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
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SettingsSection {
    pub title: String,
    pub fields: Vec<SettingsFieldDef>,
}

/// Full schema for a settings category.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct SettingsSchema {
    pub sections: Vec<SettingsSection>,
}

/// Schema for a single settings category, including its name and label.
#[derive(Debug, Clone, Serialize)]
pub struct CategorySchemaDto {
    pub name: String,
    pub label: String,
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
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
}

/// Trait implemented by subsystem config structs to participate in the unified
/// settings load/save pipeline.
pub trait SettingsProvider: Resource + Default + Clone + Sized {
    /// Stable settings key, e.g. `"physics"` -> `settings://physics`.
    const KEY: &'static str;

    /// Physical project settings scope. Most providers are project-wide.
    const SCOPE: SettingsScope = SettingsScope::Project;

    /// Human-readable name shown in the editor settings panel.
    const DISPLAY_NAME: &'static str;

    /// Deserialize from the baked value table stored in `.acaciadata`.
    fn from_value_table(table: &Table) -> Result<Self, SettingsError>;

    /// Convert to a format-neutral value table.
    fn to_value_table(&self) -> Result<Table, SettingsError>;

    /// Return a validated copy with all fields clamped to safe ranges.
    /// Default implementation is a no-op clone.
    fn validated(&self) -> Self {
        self.clone()
    }

    /// Apply derived runtime resources after this settings object is loaded
    /// or installed as a default resource.
    fn apply_to_world(&self, _world: &mut acacia_ecs::World) {}

    /// Whether this settings type has a companion `.toml` file with structured
    /// data (e.g. input action maps, audio bus graph).
    fn has_companion() -> bool {
        false
    }

    /// Return the schema describing this settings type's fields for the editor.
    /// Returns an empty schema by default (no UI fields).
    fn schema() -> SettingsSchema {
        SettingsSchema::default()
    }
}

/// Type-erased descriptor for a registered settings type. Stores monomorphized
/// function pointers so the registry can load/save without knowing the concrete type.
pub struct SettingsDescriptor {
    pub scope: SettingsScope,
    pub key: &'static str,
    pub display_name: &'static str,
    pub has_companion: bool,
    /// Load from a baked value table and insert as a validated resource into the world.
    pub load_fn: fn(&mut acacia_ecs::World, &Table) -> Result<(), SettingsError>,
    /// Return the UI schema for this settings type.
    pub schema_fn: fn() -> SettingsSchema,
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

    /// Register a settings type. Duplicate keys are ignored and logged.
    pub fn register<T: SettingsProvider>(&mut self) {
        if let Err(error) = self.try_register::<T>() {
            tracing::warn!("{error}");
        }
    }

    /// Register a settings type, returning an error if the key already exists.
    pub fn try_register<T: SettingsProvider>(&mut self) -> Result<(), SettingsError> {
        if self
            .descriptors
            .iter()
            .any(|descriptor| descriptor.key == T::KEY)
        {
            return Err(SettingsError::DuplicateKey(T::KEY));
        }

        self.descriptors.push(SettingsDescriptor {
            scope: T::SCOPE,
            key: T::KEY,
            display_name: T::DISPLAY_NAME,
            has_companion: T::has_companion(),
            load_fn: |world, table| {
                let config = T::from_value_table(table)?.validated();
                config.apply_to_world(world);
                world.insert_resource(config);
                Ok(())
            },
            schema_fn: T::schema,
        });
        Ok(())
    }

    /// Find a descriptor by key.
    pub fn get(&self, key: &str) -> Option<&SettingsDescriptor> {
        self.descriptors
            .iter()
            .find(|descriptor| descriptor.key == key)
    }

    /// Return all registered settings schemas keyed by category.
    pub fn all_schemas(&self) -> Vec<CategorySchemaDto> {
        self.descriptors
            .iter()
            .map(|descriptor| CategorySchemaDto {
                name: descriptor.key.to_string(),
                label: descriptor.display_name.to_string(),
                sections: (descriptor.schema_fn)().sections,
            })
            .collect()
    }
}

/// Derive the stable asset ID for a project setting key.
pub fn settings_asset_id(key: &str) -> String {
    format!("settings://{key}")
}

#[cfg(test)]
pub(crate) fn bake_settings_fixture(source: &str) -> Vec<u8> {
    let table = toml::from_str::<Table>(source).expect("settings fixture must parse");
    acacia_binary::binary_value::encode(&Value::Table(table))
}

#[cfg(test)]
#[path = "settings/tests.rs"]
mod tests;
