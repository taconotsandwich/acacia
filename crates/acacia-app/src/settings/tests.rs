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
                .and_then(|value| value.as_integer())
                .unwrap_or(42) as i32,
            name: table
                .get("name")
                .and_then(|value| value.as_str())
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

#[derive(Clone, Default)]
struct RejectingConfig;

impl Resource for RejectingConfig {}

impl SettingsProvider for RejectingConfig {
    const KEY: &'static str = "rejecting";
    const DISPLAY_NAME: &'static str = "Rejecting Settings";

    fn from_toml_table(_table: &toml::Table) -> Result<Self, SettingsError> {
        Err(SettingsError::InvalidValue {
            field: "value".to_string(),
            message: "rejected for testing".to_string(),
        })
    }

    fn to_toml_table(&self) -> Result<toml::Table, SettingsError> {
        Ok(toml::Table::new())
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
            flag: table
                .get("flag")
                .and_then(|value| value.as_bool())
                .unwrap_or(false),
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

    let descriptor = registry.get("test").unwrap();
    assert_eq!(descriptor.key, "test");
    assert_eq!(descriptor.display_name, "Test Settings");
    assert!(!descriptor.has_companion);

    let descriptor = registry.get("other").unwrap();
    assert_eq!(descriptor.key, "other");
    assert!(descriptor.has_companion);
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
    assert!(scan_settings_dir(dir.path()).is_empty());
}

#[test]
fn scan_settings_dir_does_not_read_legacy_directory() {
    let dir = tempfile::tempdir().unwrap();
    let legacy = dir.path().join("ProjectSettings");
    std::fs::create_dir_all(&legacy).unwrap();
    std::fs::write(
        legacy.join("physics.acaciadata"),
        "gravity = [0.0, -9.81, 0.0]\n",
    )
    .unwrap();

    assert!(scan_settings_dir(dir.path()).is_empty());
}

#[test]
fn scan_settings_dir_finds_files() {
    let dir = tempfile::tempdir().unwrap();
    let settings_dir = SettingsScope::Project.directory(dir.path());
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
    let settings_dir = SettingsScope::Project.directory(dir.path());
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
fn load_all_settings_reports_invalid_toml() {
    let dir = tempfile::tempdir().unwrap();
    let settings_dir = SettingsScope::Project.directory(dir.path());
    std::fs::create_dir_all(&settings_dir).unwrap();
    std::fs::write(settings_dir.join("broken.acaciadata"), "not = [valid").unwrap();
    let mut world = acacia_ecs::World::new();

    let report = load_all_settings(&mut world, dir.path());

    assert!(!report.is_success());
    assert!(report.summary().contains("broken.acaciadata"));
}

#[test]
fn load_all_settings_reports_provider_errors() {
    let dir = tempfile::tempdir().unwrap();
    let settings_dir = SettingsScope::Project.directory(dir.path());
    std::fs::create_dir_all(&settings_dir).unwrap();
    std::fs::write(
        settings_dir.join("rejecting.acaciadata"),
        "value = \"not-an-integer\"\n",
    )
    .unwrap();
    let mut world = acacia_ecs::World::new();
    let mut registry = SettingsRegistry::new();
    registry.register::<RejectingConfig>();
    world.insert_resource(registry);

    let report = load_all_settings(&mut world, dir.path());

    assert!(!report.is_success());
    assert!(report
        .summary()
        .contains("Failed to load settings 'rejecting'"));
}

#[test]
fn scan_settings_dir_excludes_user_scope() {
    let dir = tempfile::tempdir().unwrap();
    let user_dir = SettingsScope::User.directory(dir.path());
    let player_dir = SettingsScope::Player.directory(dir.path());
    std::fs::create_dir_all(&user_dir).unwrap();
    std::fs::create_dir_all(&player_dir).unwrap();
    std::fs::write(user_dir.join("editor.acaciadata"), "grid_size = 32\n").unwrap();
    std::fs::write(
        player_dir.join("player.acaciadata"),
        "default_width = 1280\n",
    )
    .unwrap();

    let result = scan_settings_dir(dir.path());
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].scope, SettingsScope::Player);
    assert_eq!(result[0].key, "player");
}

#[test]
fn load_all_settings_applies_matching_files() {
    let dir = tempfile::tempdir().unwrap();
    let settings_dir = SettingsScope::Project.directory(dir.path());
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
fn scoped_tables_reject_a_provider_in_the_wrong_scope() {
    let mut world = acacia_ecs::World::new();
    world.insert_resource(TestConfig::default());
    let mut registry = SettingsRegistry::new();
    registry.register::<TestConfig>();
    world.insert_resource(registry);

    let mut table = toml::Table::new();
    table.insert("value".to_string(), toml::Value::Integer(200));
    load_scoped_settings_tables(
        &mut world,
        [(SettingsScope::Player, "test".to_string(), table)],
    );

    assert_eq!(world.resource::<TestConfig>().value, 42);
}

#[test]
fn load_all_settings_keeps_defaults_when_no_file() {
    let dir = tempfile::tempdir().unwrap();
    let settings_dir = SettingsScope::Project.directory(dir.path());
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
    let settings_dir = SettingsScope::Project.directory(dir.path());
    std::fs::create_dir_all(&settings_dir).unwrap();
    std::fs::write(settings_dir.join("unknown.acaciadata"), "foo = \"bar\"\n").unwrap();

    let mut world = acacia_ecs::World::new();
    let mut registry = SettingsRegistry::new();
    registry.register::<TestConfig>();
    world.insert_resource(registry);

    load_all_settings(&mut world, dir.path());
}

#[test]
fn decode_settings_table_reads_binary_and_text() {
    let mut table = toml::Table::new();
    table.insert("value".to_string(), toml::Value::Integer(7));

    let bytes = acacia_binary::binary_value::encode(&toml::Value::Table(table.clone()));
    assert!(bytes.starts_with(b"AVAL"));
    assert_eq!(decode_settings_table(&bytes).unwrap(), table);

    let parsed = decode_settings_table(b"value = 7\n").unwrap();
    assert_eq!(
        parsed.get("value").and_then(|value| value.as_integer()),
        Some(7)
    );
}
