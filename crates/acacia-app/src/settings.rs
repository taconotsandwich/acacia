use std::io;
use std::path::Path;

use acacia_ecs::Resource;
use serde::Serialize;

mod files;

pub use files::{scan_settings_dir, SettingsFile, SettingsScope};

// ---------------------------------------------------------------------------
// Schema types -- describe settings fields for the editor UI.
// ---------------------------------------------------------------------------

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

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Errors that can occur when loading or saving settings.
#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    #[error("TOML parse error: {0}")]
    TomlParse(#[from] toml::de::Error),
    #[error("TOML serialize error: {0}")]
    TomlSerialize(#[from] toml::ser::Error),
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

    /// Deserialize from a TOML table (the parsed `.acaciadata` content).
    fn from_toml_table(table: &toml::Table) -> Result<Self, SettingsError>;

    /// Serialize to a TOML table for writing back to disk.
    fn to_toml_table(&self) -> Result<toml::Table, SettingsError>;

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
    /// Load from a TOML table and insert as a validated resource into the world.
    pub load_fn: fn(&mut acacia_ecs::World, &toml::Table) -> Result<(), SettingsError>,
    /// Read the current resource from the world and serialize to a TOML table.
    pub save_fn: fn(&acacia_ecs::World) -> Result<toml::Table, SettingsError>,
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
        if let Err(e) = self.try_register::<T>() {
            tracing::warn!("{e}");
        }
    }

    /// Register a settings type, returning an error if the key already exists.
    pub fn try_register<T: SettingsProvider>(&mut self) -> Result<(), SettingsError> {
        if self.descriptors.iter().any(|d| d.key == T::KEY) {
            return Err(SettingsError::DuplicateKey(T::KEY));
        }

        self.descriptors.push(SettingsDescriptor {
            scope: T::SCOPE,
            key: T::KEY,
            display_name: T::DISPLAY_NAME,
            has_companion: T::has_companion(),
            load_fn: |world, table| {
                let config = T::from_toml_table(table)?.validated();
                config.apply_to_world(world);
                world.insert_resource(config);
                Ok(())
            },
            save_fn: |world| {
                let config = world.resource::<T>();
                config.to_toml_table()
            },
            schema_fn: T::schema,
        });
        Ok(())
    }

    /// Find a descriptor by key.
    pub fn get(&self, key: &str) -> Option<&SettingsDescriptor> {
        self.descriptors.iter().find(|d| d.key == key)
    }

    /// Return all registered settings schemas keyed by category.
    pub fn all_schemas(&self) -> Vec<CategorySchemaDto> {
        self.descriptors
            .iter()
            .map(|d| CategorySchemaDto {
                name: d.key.to_string(),
                label: d.display_name.to_string(),
                sections: (d.schema_fn)().sections,
            })
            .collect()
    }
}

/// Derive the stable asset ID for a project setting key.
pub fn settings_asset_id(key: &str) -> String {
    format!("settings://{key}")
}

/// Load all settings files from a project directory and apply them to the world
/// using the registered `SettingsDescriptor` load functions.
///
/// Settings files that have no matching descriptor are skipped (they may be
/// consumed by C# or other systems). Settings types that have no file on disk
/// keep their default resource values.
pub fn load_all_settings(world: &mut acacia_ecs::World, project_path: &Path) {
    load_scoped_settings_tables(
        world,
        scan_settings_dir(project_path)
            .into_iter()
            .map(|file| (file.scope, file.key, file.data)),
    );
}

/// Load parsed settings tables and apply them to the world using the
/// registered `SettingsDescriptor` load functions.
pub fn load_settings_tables(
    world: &mut acacia_ecs::World,
    files: impl IntoIterator<Item = (String, toml::Table)>,
) {
    load_matching_settings_tables(
        world,
        files.into_iter().map(|(key, table)| (None, key, table)),
    );
}

/// Load parsed settings tables only when their physical scope matches the
/// registered provider.
pub fn load_scoped_settings_tables(
    world: &mut acacia_ecs::World,
    files: impl IntoIterator<Item = (SettingsScope, String, toml::Table)>,
) {
    load_matching_settings_tables(
        world,
        files
            .into_iter()
            .map(|(scope, key, table)| (Some(scope), key, table)),
    );
}

fn load_matching_settings_tables(
    world: &mut acacia_ecs::World,
    files: impl IntoIterator<Item = (Option<SettingsScope>, String, toml::Table)>,
) {
    let registry = match world.get_resource::<SettingsRegistry>() {
        Some(r) => r,
        None => return,
    };

    // Collect matching (descriptor_index, table) pairs so we can drop the
    // immutable borrow on the registry before mutating the world.
    let to_load: Vec<(usize, String, toml::Table)> = files
        .into_iter()
        .filter_map(|(scope, key, table)| {
            let idx = registry.descriptors.iter().position(|descriptor| {
                descriptor.key == key && scope.is_none_or(|scope| descriptor.scope == scope)
            })?;
            Some((idx, key, table))
        })
        .collect();

    // Now load each one. We need to re-borrow the registry inside the loop
    // because load_fn takes &mut World.
    for (idx, key, table) in to_load {
        let load_fn = {
            let registry = world.resource::<SettingsRegistry>();
            registry.descriptors[idx].load_fn
        };
        if let Err(e) = load_fn(world, &table) {
            tracing::warn!("Failed to load settings '{key}': {e}");
        }
    }
}

#[cfg(test)]
#[path = "settings/tests.rs"]
mod tests;
