use std::io;
use std::path::{Path, PathBuf};

use acacia_ecs::Resource;
use serde::Serialize;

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
    /// The current desktop backend persists this under `ProjectSettings/`.
    const KEY: &'static str;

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

/// A loaded `.acaciadata` file from `ProjectSettings/`.
pub struct SettingsFile {
    pub key: String,
    pub path: PathBuf,
    pub data: toml::Table,
}

/// Scan `{project}/ProjectSettings/` and load all `.acaciadata` files.
/// Returns a vec of `SettingsFile` entries sorted by key.
/// A missing directory is not an error -- returns an empty vec.
pub fn scan_settings_dir(project_path: &Path) -> Vec<SettingsFile> {
    let settings_dir = project_path.join("ProjectSettings");
    if !settings_dir.is_dir() {
        return Vec::new();
    }

    let read_dir = match std::fs::read_dir(&settings_dir) {
        Ok(d) => d,
        Err(_) => return Vec::new(),
    };

    let mut entries = Vec::new();
    for entry in read_dir.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("acaciadata") {
            continue;
        }

        let key = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();

        if key.is_empty() {
            continue;
        }

        match std::fs::read_to_string(&path) {
            Ok(content) => match content.parse::<toml::Table>() {
                Ok(table) => {
                    entries.push(SettingsFile {
                        key,
                        path: path.clone(),
                        data: table,
                    });
                }
                Err(e) => {
                    tracing::warn!("Failed to parse {}: {e}", path.display());
                }
            },
            Err(e) => {
                tracing::warn!("Failed to read {}: {e}", path.display());
            }
        }
    }

    entries.sort_by(|a, b| a.key.cmp(&b.key));
    entries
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
    let files = scan_settings_dir(project_path);
    load_settings_tables(world, files.into_iter().map(|file| (file.key, file.data)));
}

/// Load parsed settings tables and apply them to the world using the
/// registered `SettingsDescriptor` load functions.
pub fn load_settings_tables(
    world: &mut acacia_ecs::World,
    files: impl IntoIterator<Item = (String, toml::Table)>,
) {
    let registry = match world.get_resource::<SettingsRegistry>() {
        Some(r) => r,
        None => return,
    };

    // Collect matching (descriptor_index, table) pairs so we can drop the
    // immutable borrow on the registry before mutating the world.
    let to_load: Vec<(usize, String, toml::Table)> = files
        .into_iter()
        .filter_map(|(key, table)| {
            let idx = registry
                .descriptors
                .iter()
                .position(|descriptor| descriptor.key == key)?;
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
mod tests {
    use super::*;

    #[derive(Debug, Clone, PartialEq)]
    struct TestConfig {
        pub value: i32,
        pub name: String,
    }

    impl Default for TestConfig {
        fn default() -> Self {
            Self {
                value: 42,
                name: "default".to_string(),
            }
        }
    }

    impl Resource for TestConfig {}

    impl SettingsProvider for TestConfig {
        const KEY: &'static str = "test";
        const DISPLAY_NAME: &'static str = "Test Settings";

        fn from_toml_table(table: &toml::Table) -> Result<Self, SettingsError> {
            Ok(Self {
                value: table
                    .get("value")
                    .and_then(|v| v.as_integer())
                    .unwrap_or(42) as i32,
                name: table
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("default")
                    .to_string(),
            })
        }

        fn to_toml_table(&self) -> Result<toml::Table, SettingsError> {
            let mut table = toml::Table::new();
            table.insert("value".to_string(), toml::Value::Integer(self.value as i64));
            table.insert("name".to_string(), toml::Value::String(self.name.clone()));
            Ok(table)
        }

        fn validated(&self) -> Self {
            Self {
                value: self.value.max(0),
                ..self.clone()
            }
        }
    }

    #[derive(Debug, Clone, Default, PartialEq)]
    struct OtherConfig {
        pub flag: bool,
    }

    impl Resource for OtherConfig {}

    impl SettingsProvider for OtherConfig {
        const KEY: &'static str = "other";
        const DISPLAY_NAME: &'static str = "Other Settings";

        fn from_toml_table(table: &toml::Table) -> Result<Self, SettingsError> {
            Ok(Self {
                flag: table.get("flag").and_then(|v| v.as_bool()).unwrap_or(false),
            })
        }

        fn to_toml_table(&self) -> Result<toml::Table, SettingsError> {
            let mut table = toml::Table::new();
            table.insert("flag".to_string(), toml::Value::Boolean(self.flag));
            Ok(table)
        }

        fn has_companion() -> bool {
            true
        }
    }

    #[test]
    fn registry_register_and_get() {
        let mut registry = SettingsRegistry::new();
        registry.register::<TestConfig>();
        registry.register::<OtherConfig>();

        assert_eq!(registry.descriptors.len(), 2);

        let desc = registry.get("test").unwrap();
        assert_eq!(desc.key, "test");
        assert_eq!(desc.display_name, "Test Settings");
        assert!(!desc.has_companion);

        let desc = registry.get("other").unwrap();
        assert_eq!(desc.key, "other");
        assert!(desc.has_companion);
    }

    #[test]
    fn registry_duplicate_key_returns_error_and_register_ignores() {
        let mut registry = SettingsRegistry::new();
        registry.register::<TestConfig>();
        assert!(matches!(
            registry.try_register::<TestConfig>(),
            Err(SettingsError::DuplicateKey("test"))
        ));
        registry.register::<TestConfig>();
        assert_eq!(registry.descriptors.len(), 1);
    }

    #[test]
    fn registry_get_missing_returns_none() {
        let registry = SettingsRegistry::new();
        assert!(registry.get("nonexistent").is_none());
    }

    #[test]
    fn descriptor_load_fn_inserts_resource() {
        let mut world = acacia_ecs::World::new();
        let mut registry = SettingsRegistry::new();
        registry.register::<TestConfig>();

        let mut table = toml::Table::new();
        table.insert("value".to_string(), toml::Value::Integer(99));
        table.insert(
            "name".to_string(),
            toml::Value::String("loaded".to_string()),
        );

        let load_fn = registry.descriptors[0].load_fn;
        load_fn(&mut world, &table).unwrap();

        let config = world.resource::<TestConfig>();
        assert_eq!(config.value, 99);
        assert_eq!(config.name, "loaded");
    }

    #[test]
    fn descriptor_load_fn_validates() {
        let mut world = acacia_ecs::World::new();
        let mut registry = SettingsRegistry::new();
        registry.register::<TestConfig>();

        let mut table = toml::Table::new();
        table.insert("value".to_string(), toml::Value::Integer(-10));

        let load_fn = registry.descriptors[0].load_fn;
        load_fn(&mut world, &table).unwrap();

        let config = world.resource::<TestConfig>();
        assert_eq!(config.value, 0, "negative value should be clamped to 0");
    }

    #[test]
    fn descriptor_save_fn_reads_resource() {
        let mut world = acacia_ecs::World::new();
        world.insert_resource(TestConfig {
            value: 77,
            name: "saved".to_string(),
        });

        let mut registry = SettingsRegistry::new();
        registry.register::<TestConfig>();

        let save_fn = registry.descriptors[0].save_fn;
        let table = save_fn(&world).unwrap();

        assert_eq!(table.get("value").unwrap().as_integer(), Some(77));
        assert_eq!(table.get("name").unwrap().as_str(), Some("saved"));
    }

    #[test]
    fn from_toml_table_round_trip() {
        let config = TestConfig {
            value: 123,
            name: "roundtrip".to_string(),
        };
        let table = config.to_toml_table().unwrap();
        let restored = TestConfig::from_toml_table(&table).unwrap();
        assert_eq!(config, restored);
    }

    #[test]
    fn settings_asset_id_format() {
        assert_eq!(settings_asset_id("physics"), "settings://physics");
        assert_eq!(settings_asset_id("audio_mixer"), "settings://audio_mixer");
    }

    #[test]
    fn scan_settings_dir_missing_dir() {
        let dir = tempfile::tempdir().unwrap();
        let result = scan_settings_dir(dir.path());
        assert!(result.is_empty());
    }

    #[test]
    fn scan_settings_dir_finds_files() {
        let dir = tempfile::tempdir().unwrap();
        let settings_dir = dir.path().join("ProjectSettings");
        std::fs::create_dir_all(&settings_dir).unwrap();

        std::fs::write(
            settings_dir.join("physics.acaciadata"),
            "gravity = [0.0, -9.81, 0.0]\n",
        )
        .unwrap();
        std::fs::write(
            settings_dir.join("input.acaciadata"),
            "default_scheme = \"KeyboardMouse\"\n",
        )
        .unwrap();
        std::fs::write(settings_dir.join("notes.txt"), "not settings").unwrap();

        let result = scan_settings_dir(dir.path());
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].key, "input");
        assert_eq!(result[1].key, "physics");
    }

    #[test]
    fn scan_settings_dir_skips_invalid_toml() {
        let dir = tempfile::tempdir().unwrap();
        let settings_dir = dir.path().join("ProjectSettings");
        std::fs::create_dir_all(&settings_dir).unwrap();

        std::fs::write(
            settings_dir.join("broken.acaciadata"),
            "this is not { valid toml ===",
        )
        .unwrap();
        std::fs::write(settings_dir.join("good.acaciadata"), "type = \"Good\"\n").unwrap();

        let result = scan_settings_dir(dir.path());
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].key, "good");
    }

    #[test]
    fn load_all_settings_applies_matching_files() {
        let dir = tempfile::tempdir().unwrap();
        let settings_dir = dir.path().join("ProjectSettings");
        std::fs::create_dir_all(&settings_dir).unwrap();

        std::fs::write(
            settings_dir.join("test.acaciadata"),
            "value = 200\nname = \"fromfile\"\n",
        )
        .unwrap();

        let mut world = acacia_ecs::World::new();
        world.insert_resource(TestConfig::default());

        let mut registry = SettingsRegistry::new();
        registry.register::<TestConfig>();
        world.insert_resource(registry);

        load_all_settings(&mut world, dir.path());

        let config = world.resource::<TestConfig>();
        assert_eq!(config.value, 200);
        assert_eq!(config.name, "fromfile");
    }

    #[test]
    fn load_all_settings_keeps_defaults_when_no_file() {
        let dir = tempfile::tempdir().unwrap();
        let settings_dir = dir.path().join("ProjectSettings");
        std::fs::create_dir_all(&settings_dir).unwrap();

        let mut world = acacia_ecs::World::new();
        world.insert_resource(TestConfig::default());

        let mut registry = SettingsRegistry::new();
        registry.register::<TestConfig>();
        world.insert_resource(registry);

        load_all_settings(&mut world, dir.path());

        let config = world.resource::<TestConfig>();
        assert_eq!(config.value, 42);
        assert_eq!(config.name, "default");
    }

    #[test]
    fn load_all_settings_skips_unknown_files() {
        let dir = tempfile::tempdir().unwrap();
        let settings_dir = dir.path().join("ProjectSettings");
        std::fs::create_dir_all(&settings_dir).unwrap();

        std::fs::write(settings_dir.join("unknown.acaciadata"), "foo = \"bar\"\n").unwrap();

        let mut world = acacia_ecs::World::new();
        let mut registry = SettingsRegistry::new();
        registry.register::<TestConfig>();
        world.insert_resource(registry);

        load_all_settings(&mut world, dir.path());
    }
}
