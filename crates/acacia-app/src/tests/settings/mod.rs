use alloc::string::ToString;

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
    const TYPE_NAME: Option<&'static str> = Some("TestSettingsAsset");

    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        let value = match table.get("value") {
            None => 42,
            Some(value) => {
                let raw = value.as_integer().ok_or_else(|| SettingsError::InvalidValue {
                    field: "value".to_string(),
                    message: "expected an integer".to_string(),
                })?;
                let converted = i32::try_from(raw).map_err(|_| SettingsError::InvalidValue {
                    field: "value".to_string(),
                    message: format!("{raw} is outside the i32 range"),
                })?;
                if converted < 0 {
                    return Err(SettingsError::InvalidValue {
                        field: "value".to_string(),
                        message: "must be non-negative".to_string(),
                    });
                }
                converted
            }
        };
        let name = match table.get("name") {
            None => "default".to_string(),
            Some(value) => value
                .as_str()
                .map(str::to_string)
                .ok_or_else(|| SettingsError::InvalidValue {
                    field: "name".to_string(),
                    message: "expected a string".to_string(),
                })?,
        };
        Ok(Self { value, name })
    }
}

impl AuthoringSettingsProvider for TestConfig {
    const DISPLAY_NAME: &'static str = "Test Settings";

    fn to_value_table(&self) -> Result<Table, SettingsError> {
        let mut table = Table::new();
        table.insert("value".to_string(), Value::Integer(self.value as i64));
        table.insert("name".to_string(), Value::String(self.name.clone()));
        Ok(table)
    }
}

#[derive(Clone, Default)]
struct RejectingConfig;

impl Resource for RejectingConfig {}

impl SettingsProvider for RejectingConfig {
    const KEY: &'static str = "rejecting";
    const TYPE_NAME: Option<&'static str> = None;

    fn from_value_table(_table: &Table) -> Result<Self, SettingsError> {
        Err(SettingsError::InvalidValue {
            field: "value".to_string(),
            message: "rejected for testing".to_string(),
        })
    }
}

impl AuthoringSettingsProvider for RejectingConfig {
    const DISPLAY_NAME: &'static str = "Rejecting Settings";

    fn to_value_table(&self) -> Result<Table, SettingsError> {
        Ok(Table::new())
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
struct OtherConfig {
    pub flag: bool,
}

impl Resource for OtherConfig {}

impl SettingsProvider for OtherConfig {
    const KEY: &'static str = "other";
    const TYPE_NAME: Option<&'static str> = None;

    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        let flag = match table.get("flag") {
            None => false,
            Some(value) => value.as_bool().ok_or_else(|| SettingsError::InvalidValue {
                field: "flag".to_string(),
                message: "expected a boolean".to_string(),
            })?,
        };
        Ok(Self { flag })
    }
}

impl AuthoringSettingsProvider for OtherConfig {
    const DISPLAY_NAME: &'static str = "Other Settings";

    fn to_value_table(&self) -> Result<Table, SettingsError> {
        let mut table = Table::new();
        table.insert("flag".to_string(), Value::Boolean(self.flag));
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
    assert_eq!(descriptor.type_name, Some("TestSettingsAsset"));
    assert_eq!(TestConfig::DISPLAY_NAME, "Test Settings");
    assert!(!TestConfig::has_companion());

    let descriptor = registry.get("other").unwrap();
    assert_eq!(descriptor.key, "other");
    assert_eq!(descriptor.type_name, None);
    assert!(OtherConfig::has_companion());
}

#[test]
fn registry_duplicate_key_returns_error() {
    let mut registry = SettingsRegistry::new();
    registry.register::<TestConfig>();
    assert!(matches!(
        registry.try_register::<TestConfig>(),
        Err(SettingsError::DuplicateKey("test"))
    ));
}

#[test]
#[should_panic(expected = "settings provider with key 'test' already registered")]
fn registry_register_rejects_duplicate_keys() {
    let mut registry = SettingsRegistry::new();
    registry.register::<TestConfig>();
    registry.register::<TestConfig>();
}

#[test]
fn registry_get_missing_returns_none() {
    let registry = SettingsRegistry::new();
    assert!(registry.get("nonexistent").is_none());
}

#[test]
fn descriptor_prepare_fn_inserts_resource() {
    let mut world = acacia_ecs::World::new();
    let mut registry = SettingsRegistry::new();
    registry.register::<TestConfig>();

    let mut table = Table::new();
    table.insert("value".to_string(), Value::Integer(99));
    table.insert("name".to_string(), Value::String("loaded".to_string()));

    let prepare_fn = registry.descriptors[0].prepare_fn;
    let apply = prepare_fn(&world, &table).unwrap();
    apply(&mut world);

    let config = world.resource::<TestConfig>();
    assert_eq!(config.value, 99);
    assert_eq!(config.name, "loaded");
}

#[test]
fn descriptor_prepare_fn_rejects_invalid_ranges_without_mutation() {
    let world = acacia_ecs::World::new();
    let mut registry = SettingsRegistry::new();
    registry.register::<TestConfig>();

    let mut table = Table::new();
    table.insert("value".to_string(), Value::Integer(-10));

    let prepare_fn = registry.descriptors[0].prepare_fn;
    assert!(prepare_fn(&world, &table).is_err());

    assert!(world.get_resource::<TestConfig>().is_none());
}

#[test]
fn value_table_round_trip() {
    let config = TestConfig {
        value: 123,
        name: "roundtrip".to_string(),
    };
    let table = config.to_value_table().unwrap();
    let restored = TestConfig::from_value_table(&table).unwrap();
    assert_eq!(config, restored);
}

#[test]
fn settings_asset_id_format() {
    assert_eq!(settings_asset_id("physics3d"), "settings://physics3d");
    assert_eq!(settings_asset_id("audio_mixer"), "settings://audio_mixer");
}

#[test]
#[cfg(feature = "std")]
fn scan_settings_dir_missing_dir() {
    let dir = tempfile::tempdir().unwrap();
    assert!(scan_settings_dir(dir.path()).unwrap().is_empty());
}

#[test]
#[cfg(feature = "std")]
fn scan_settings_dir_finds_files() {
    let dir = tempfile::tempdir().unwrap();
    let settings_dir = SettingsScope::Project.directory(dir.path(), None).unwrap();
    std::fs::create_dir_all(&settings_dir).unwrap();

    std::fs::write(
        settings_dir.join("physics3d.acaciadata"),
        bake_settings_fixture("gravity = [0.0, -9.81, 0.0]\n"),
    )
    .unwrap();
    std::fs::write(
        settings_dir.join("input.acaciadata"),
        bake_settings_fixture("log_capacity = 120\n"),
    )
    .unwrap();
    std::fs::write(settings_dir.join("notes.txt"), "not settings").unwrap();

    let result = scan_settings_dir(dir.path()).unwrap();
    assert_eq!(result.len(), 2);
    assert_eq!(result[0].key, "input");
    assert_eq!(result[1].key, "physics3d");
}

#[test]
#[cfg(feature = "std")]
fn scan_authored_settings_dir_reads_source_settings() {
    let dir = tempfile::tempdir().unwrap();
    let settings_dir = SettingsScope::Project.directory(dir.path(), None).unwrap();
    std::fs::create_dir_all(&settings_dir).unwrap();
    std::fs::write(settings_dir.join("input.acaciadata"), "log_capacity = 120\n").unwrap();

    let files = scan_authored_settings_dir(dir.path()).unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].key, "input");
    assert_eq!(files[0].data["log_capacity"], Value::Integer(120));
    assert!(scan_settings_dir(dir.path()).is_err());
}

/// Only the player's persistence settings and the project's testing
/// settings are authoring-only, each in its own scope alone.
#[test]
#[cfg(feature = "std")]
fn only_authoring_tools_read_the_player_persistence_and_project_testing_settings() {
    assert!(is_authoring_only_settings(SettingsScope::Player, "persistence"));
    assert!(is_authoring_only_settings(
        crate::TestingSettings::SCOPE,
        crate::TestingSettings::KEY
    ));
    for (scope, key) in [
        (SettingsScope::Project, "persistence"),
        (SettingsScope::User, "persistence"),
        (SettingsScope::Player, "testing"),
        (SettingsScope::Player, "player"),
        (SettingsScope::Player, "persistence.acaciadata"),
    ] {
        assert!(!is_authoring_only_settings(scope, key), "{scope:?} {key}");
    }
}

/// A project whose authored settings hold the files only authoring tools
/// read beside its `test` settings.
#[cfg(feature = "std")]
fn project_with_authoring_only_settings() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let project = SettingsScope::Project.directory(dir.path(), None).unwrap();
    let player = SettingsScope::Player.directory(dir.path(), None).unwrap();
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&player).unwrap();
    std::fs::write(project.join("test.acaciadata"), "value = 200\nname = \"fromfile\"\n").unwrap();
    std::fs::write(
        project.join("testing.acaciadata"),
        "json_report = \"ci/results.json\"\n",
    )
    .unwrap();
    std::fs::write(player.join("persistence.acaciadata"), "max_save_slots = 3\n").unwrap();
    dir
}

#[cfg(feature = "std")]
fn world_with_test_settings() -> acacia_ecs::World {
    let mut world = acacia_ecs::World::new();
    world.insert_resource(TestConfig::default());
    let mut registry = SettingsRegistry::new();
    registry.register::<TestConfig>();
    world.insert_resource(registry);
    world
}

#[test]
#[cfg(feature = "std")]
fn authored_runtime_settings_load_without_the_files_only_authoring_tools_read() {
    let dir = project_with_authoring_only_settings();
    let mut world = world_with_test_settings();

    let files = load_authored_runtime_settings(&mut world, dir.path(), |_| true, UnownedProjectSettings::Reject)
        .unwrap_or_else(|report| panic!("{}", report.summary()));

    let loaded: Vec<_> = files.iter().map(|file| (file.scope, file.key.as_str())).collect();
    assert_eq!(loaded, [(SettingsScope::Project, "test")]);
    assert_eq!(files[0].data["value"], Value::Integer(200));
    let config = world.resource::<TestConfig>();
    assert_eq!((config.value, config.name.as_str()), (200, "fromfile"));
    // The scan the editor's settings pages read keeps every file.
    assert_eq!(scan_authored_settings_dir(dir.path()).unwrap().len(), 3);
}

/// A file the game does not read stays out, whether or not a provider owns
/// it, and the game is not asked about a file only authoring tools read.
#[test]
#[cfg(feature = "std")]
fn authored_runtime_settings_load_without_the_files_the_game_does_not_read() {
    let dir = project_with_authoring_only_settings();
    std::fs::write(
        SettingsScope::Project.file(dir.path(), None, "unowned").unwrap(),
        "value = 1\n",
    )
    .unwrap();
    let asked = core::cell::RefCell::new(Vec::new());
    let mut world = world_with_test_settings();

    let files = load_authored_runtime_settings(
        &mut world,
        dir.path(),
        |key| {
            asked.borrow_mut().push(key.to_owned());
            key == "test"
        },
        UnownedProjectSettings::Reject,
    )
    .unwrap_or_else(|report| panic!("{}", report.summary()));
    assert_eq!(files.iter().map(|file| file.key.as_str()).collect::<Vec<_>>(), ["test"]);
    assert_eq!(world.resource::<TestConfig>().value, 200);
    let mut asked = asked.into_inner();
    asked.sort();
    assert_eq!(asked, ["test", "unowned"]);

    let mut world = world_with_test_settings();
    let files = load_authored_runtime_settings(&mut world, dir.path(), |_| false, UnownedProjectSettings::Reject)
        .unwrap_or_else(|report| panic!("{}", report.summary()));
    assert!(files.is_empty());
    assert_eq!(world.resource::<TestConfig>().value, 42);
}

/// The key alone does not make a file authoring-only: persistence settings
/// in the project scope have no provider, and nothing loads.
#[test]
#[cfg(feature = "std")]
fn authored_runtime_settings_refuse_persistence_settings_outside_the_player_scope() {
    let dir = project_with_authoring_only_settings();
    std::fs::write(
        SettingsScope::Project.file(dir.path(), None, "persistence").unwrap(),
        "max_save_slots = 3\n",
    )
    .unwrap();
    let mut world = world_with_test_settings();

    let report =
        load_authored_runtime_settings(&mut world, dir.path(), |_| true, UnownedProjectSettings::Reject).unwrap_err();

    assert_eq!(
        report.errors(),
        ["Cannot load settings 'persistence': no registered settings provider owns that key"]
    );
    assert_eq!(world.resource::<TestConfig>().value, 42);
}

#[test]
#[cfg(feature = "std")]
fn authored_runtime_settings_report_a_file_that_does_not_parse() {
    let dir = project_with_authoring_only_settings();
    std::fs::write(
        SettingsScope::Project.file(dir.path(), None, "broken").unwrap(),
        "not = [valid",
    )
    .unwrap();
    let mut world = world_with_test_settings();

    let report =
        load_authored_runtime_settings(&mut world, dir.path(), |_| true, UnownedProjectSettings::Reject).unwrap_err();

    assert_eq!(report.errors().len(), 1);
    assert!(report.summary().contains("broken.acaciadata"), "{}", report.summary());
    assert_eq!(world.resource::<TestConfig>().value, 42);
}

#[test]
#[cfg(feature = "std")]
fn scan_settings_dir_rejects_invalid_binary_without_partial_results() {
    let dir = tempfile::tempdir().unwrap();
    let settings_dir = SettingsScope::Project.directory(dir.path(), None).unwrap();
    std::fs::create_dir_all(&settings_dir).unwrap();

    std::fs::write(settings_dir.join("broken.acaciadata"), "this is not { valid toml ===").unwrap();
    std::fs::write(
        settings_dir.join("good.acaciadata"),
        bake_settings_fixture("type = \"Good\"\n"),
    )
    .unwrap();

    let error = scan_settings_dir(dir.path()).unwrap_err();
    assert_eq!(error.errors().len(), 1);
    assert!(error.to_string().contains("broken.acaciadata"));
    assert!(!error.to_string().contains("good.acaciadata"));
}

#[test]
#[cfg(feature = "std")]
fn scan_settings_dir_rejects_empty_setting_stems() {
    let dir = tempfile::tempdir().unwrap();
    let settings_dir = SettingsScope::Project.directory(dir.path(), None).unwrap();
    std::fs::create_dir_all(&settings_dir).unwrap();
    std::fs::write(
        settings_dir.join("   .acaciadata"),
        bake_settings_fixture("value = 1\n"),
    )
    .unwrap();

    let error = scan_settings_dir(dir.path()).unwrap_err();

    assert!(error.to_string().contains("empty file stem"));
}

#[test]
#[cfg(feature = "std")]
fn scan_settings_dir_keeps_a_stem_of_non_ascii_whitespace() {
    let dir = tempfile::tempdir().unwrap();
    let settings_dir = SettingsScope::Project.directory(dir.path(), None).unwrap();
    std::fs::create_dir_all(&settings_dir).unwrap();
    std::fs::write(
        settings_dir.join("\u{a0}.acaciadata"),
        bake_settings_fixture("value = 1\n"),
    )
    .unwrap();

    // A no-break space is not ASCII whitespace: the stem is a key, not blank.
    let result = scan_settings_dir(dir.path()).unwrap();

    assert_eq!(result.len(), 1);
    assert_eq!(result[0].key, "\u{a0}");
}

#[cfg(all(feature = "std", unix, not(target_os = "macos")))]
#[test]
fn scan_settings_dir_rejects_non_utf8_setting_stems() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    let dir = tempfile::tempdir().unwrap();
    let settings_dir = SettingsScope::Project.directory(dir.path(), None).unwrap();
    std::fs::create_dir_all(&settings_dir).unwrap();
    let path = settings_dir.join(OsString::from_vec([vec![0xff], b".acaciadata".to_vec()].concat()));
    std::fs::write(path, bake_settings_fixture("value = 1\n")).unwrap();

    let error = scan_settings_dir(dir.path()).unwrap_err();

    assert!(error.to_string().contains("non-UTF-8 file stem"));
}

#[test]
#[cfg(feature = "std")]
fn load_all_settings_reports_invalid_binary() {
    let dir = tempfile::tempdir().unwrap();
    let settings_dir = SettingsScope::Project.directory(dir.path(), None).unwrap();
    std::fs::create_dir_all(&settings_dir).unwrap();
    std::fs::write(settings_dir.join("broken.acaciadata"), "not = [valid").unwrap();
    let mut world = acacia_ecs::World::new();

    let report = load_all_settings(&mut world, dir.path(), UnownedProjectSettings::Reject);

    assert!(!report.is_success());
    assert!(report.summary().contains("broken.acaciadata"));
}

#[test]
fn load_all_settings_rejects_data_without_a_registry() {
    let mut world = acacia_ecs::World::new();
    let mut table = Table::new();
    table.insert("value".to_string(), Value::Integer(1));

    let report = load_settings_tables(&mut world, [("test".to_string(), table)]);

    assert!(!report.is_success());
    assert!(report.summary().contains("no SettingsRegistry is installed"));
}

#[test]
#[cfg(feature = "std")]
fn load_all_settings_reports_provider_errors() {
    let dir = tempfile::tempdir().unwrap();
    let settings_dir = SettingsScope::Project.directory(dir.path(), None).unwrap();
    std::fs::create_dir_all(&settings_dir).unwrap();
    std::fs::write(
        settings_dir.join("rejecting.acaciadata"),
        bake_settings_fixture("value = \"not-an-integer\"\n"),
    )
    .unwrap();
    let mut world = acacia_ecs::World::new();
    let mut registry = SettingsRegistry::new();
    registry.register::<RejectingConfig>();
    world.insert_resource(registry);

    let report = load_all_settings(&mut world, dir.path(), UnownedProjectSettings::Reject);

    assert!(!report.is_success());
    assert!(report.summary().contains("Failed to load settings 'rejecting'"));
}

#[test]
fn settings_batch_rejects_all_files_before_world_mutation() {
    let mut world = acacia_ecs::World::new();
    world.insert_resource(TestConfig::default());
    let mut registry = SettingsRegistry::new();
    registry.register::<TestConfig>();
    registry.register::<RejectingConfig>();
    world.insert_resource(registry);
    let mut valid = Table::new();
    valid.insert("value".to_string(), Value::Integer(200));

    let report = load_settings_tables(
        &mut world,
        [("test".to_string(), valid), ("rejecting".to_string(), Table::new())],
    );

    assert!(!report.is_success());
    assert_eq!(world.resource::<TestConfig>().value, 42);
}

#[test]
fn settings_batch_rejects_empty_keys_before_world_mutation() {
    let mut world = acacia_ecs::World::new();
    world.insert_resource(TestConfig::default());
    let mut registry = SettingsRegistry::new();
    registry.register::<TestConfig>();
    world.insert_resource(registry);

    let report = load_settings_tables(
        &mut world,
        [("test".to_string(), Table::new()), (" ".to_string(), Table::new())],
    );

    assert!(!report.is_success());
    assert!(report.summary().contains("empty key"));
    assert_eq!(world.resource::<TestConfig>().value, 42);
}

#[test]
fn settings_batch_treats_a_non_ascii_space_key_as_unregistered() {
    let mut world = acacia_ecs::World::new();
    world.insert_resource(TestConfig::default());
    let mut registry = SettingsRegistry::new();
    registry.register::<TestConfig>();
    world.insert_resource(registry);

    let report = load_settings_tables(&mut world, [("\u{a0}".to_string(), Table::new())]);

    // The key is no longer blank, so it fails the registry lookup instead.
    assert!(!report.is_success());
    assert!(!report.summary().contains("empty key"));
    assert!(
        report
            .summary()
            .contains("no registered settings provider owns that key")
    );
    assert_eq!(world.resource::<TestConfig>().value, 42);
}

#[test]
#[cfg(feature = "std")]
fn scan_settings_dir_excludes_user_scope() {
    let dir = tempfile::tempdir().unwrap();
    let user_dir = dir.path().join("settings").join(SettingsScope::User.directory_name());
    let player_dir = SettingsScope::Player.directory(dir.path(), None).unwrap();
    std::fs::create_dir_all(&user_dir).unwrap();
    std::fs::create_dir_all(&player_dir).unwrap();
    std::fs::write(
        user_dir.join("editor.acaciadata"),
        bake_settings_fixture("grid_size = 32\n"),
    )
    .unwrap();
    std::fs::write(
        player_dir.join("player.acaciadata"),
        bake_settings_fixture("default_width = 1280\n"),
    )
    .unwrap();

    let result = scan_settings_dir(dir.path()).unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].scope, SettingsScope::Player);
    assert_eq!(result[0].key, "player");
}

/// User settings are the current user's: they resolve to the user's
/// settings directory for the project, the one the editor saves them in,
/// and without user directories to nowhere, never into the project.
#[test]
#[cfg(feature = "std")]
fn user_scope_never_resolves_inside_the_project() {
    let project = tempfile::tempdir().unwrap();
    let user = tempfile::tempdir().unwrap();
    let paths = acacia_paths::AcaciaPaths::from_root(user.path());

    let file = SettingsScope::User.file(project.path(), Some(&paths), "grid").unwrap();
    assert_eq!(file, paths.project_settings_dir(project.path()).join("grid.acaciadata"));
    assert!(!file.starts_with(project.path()));
    assert_eq!(SettingsScope::User.directory(project.path(), None), None);
    assert_eq!(SettingsScope::User.file(project.path(), None, "grid"), None);
    for scope in SettingsScope::RUNTIME {
        assert!(
            scope
                .directory(project.path(), Some(&paths))
                .unwrap()
                .starts_with(project.path())
        );
    }
}

#[test]
#[cfg(feature = "std")]
fn load_all_settings_applies_matching_files() {
    let dir = tempfile::tempdir().unwrap();
    let settings_dir = SettingsScope::Project.directory(dir.path(), None).unwrap();
    std::fs::create_dir_all(&settings_dir).unwrap();
    std::fs::write(
        settings_dir.join("test.acaciadata"),
        bake_settings_fixture("value = 200\nname = \"fromfile\"\n"),
    )
    .unwrap();

    let mut world = acacia_ecs::World::new();
    world.insert_resource(TestConfig::default());
    let mut registry = SettingsRegistry::new();
    registry.register::<TestConfig>();
    world.insert_resource(registry);

    load_all_settings(&mut world, dir.path(), UnownedProjectSettings::Reject);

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

    let mut table = Table::new();
    table.insert("value".to_string(), Value::Integer(200));
    let report = load_scoped_settings_tables(
        &mut world,
        [SettingsEntry {
            scope: SettingsScope::Player,
            key: "test".to_string(),
            source: "settings/player/test.acaciadata".to_string(),
            table,
        }],
        UnownedProjectSettings::Reject,
    );

    assert!(!report.is_success());
    assert!(report.summary().contains("requires scope 'project'"));
    assert_eq!(world.resource::<TestConfig>().value, 42);
}

#[test]
#[cfg(feature = "std")]
fn load_all_settings_keeps_defaults_when_no_file() {
    let dir = tempfile::tempdir().unwrap();
    let settings_dir = SettingsScope::Project.directory(dir.path(), None).unwrap();
    std::fs::create_dir_all(&settings_dir).unwrap();

    let mut world = acacia_ecs::World::new();
    world.insert_resource(TestConfig::default());
    let mut registry = SettingsRegistry::new();
    registry.register::<TestConfig>();
    world.insert_resource(registry);

    load_all_settings(&mut world, dir.path(), UnownedProjectSettings::Reject);

    let config = world.resource::<TestConfig>();
    assert_eq!(config.value, 42);
    assert_eq!(config.name, "default");
}

#[test]
#[cfg(feature = "std")]
fn load_all_settings_rejects_unknown_files() {
    let dir = tempfile::tempdir().unwrap();
    let settings_dir = SettingsScope::Project.directory(dir.path(), None).unwrap();
    std::fs::create_dir_all(&settings_dir).unwrap();
    std::fs::write(
        settings_dir.join("unknown.acaciadata"),
        bake_settings_fixture("foo = \"bar\"\n"),
    )
    .unwrap();

    let mut world = acacia_ecs::World::new();
    let mut registry = SettingsRegistry::new();
    registry.register::<TestConfig>();
    world.insert_resource(registry);

    let report = load_all_settings(&mut world, dir.path(), UnownedProjectSettings::Reject);

    assert!(!report.is_success());
    assert!(
        report
            .summary()
            .contains("no registered settings provider owns that key")
    );
}

#[test]
fn decode_settings_table_accepts_binary_and_rejects_text() {
    let mut table = Table::new();
    table.insert("value".to_string(), Value::Integer(7));

    let bytes = acacia_binary::binary_value::encode(&Value::Table(table.clone())).unwrap();
    assert!(bytes.starts_with(b"AVAL"));
    assert_eq!(decode_settings_table(&bytes).unwrap(), table);

    assert!(decode_settings_table(b"value = 7\n").is_err());
}

#[test]
fn load_settings_tables_populates_project_settings_tables_and_strips_metadata() {
    let mut world = acacia_ecs::World::new();
    let mut registry = SettingsRegistry::new();
    registry.register::<TestConfig>();
    world.insert_resource(registry);

    let mut table = Table::new();
    table.insert(
        SETTINGS_TYPE_KEY.to_string(),
        Value::String("TestSettingsAsset".to_string()),
    );
    table.insert(SETTINGS_TABLE_ORDER_KEY.to_string(), Value::Array(Vec::new()));
    table.insert("value".to_string(), Value::Integer(99));
    table.insert("name".to_string(), Value::String("staged".to_string()));

    let report = load_settings_tables(&mut world, vec![("test".to_string(), table)]);
    assert!(report.is_success());

    let id = acacia_core::AssetId::from_stable_name("settings://test");
    let tables = world.resource::<ProjectSettingsTables>();
    let bytes = tables.get(id).expect("staged settings table bytes");
    let decoded = decode_settings_table(bytes).expect("valid encoded settings table");
    assert!(!decoded.contains_key(SETTINGS_TYPE_KEY));
    assert!(!decoded.contains_key(SETTINGS_TABLE_ORDER_KEY));
    assert_eq!(decoded.get("value"), Some(&Value::Integer(99)));
    assert_eq!(decoded.get("name"), Some(&Value::String("staged".to_string())));
}

#[test]
fn load_settings_tables_failure_leaves_project_settings_tables_untouched() {
    let mut world = acacia_ecs::World::new();
    let mut registry = SettingsRegistry::new();
    registry.register::<TestConfig>();
    registry.register::<RejectingConfig>();
    world.insert_resource(registry);

    let mut ok_table = Table::new();
    ok_table.insert("value".to_string(), Value::Integer(11));

    let report = load_settings_tables(
        &mut world,
        vec![("test".to_string(), ok_table), ("rejecting".to_string(), Table::new())],
    );
    assert!(!report.is_success());
    assert!(world.get_resource::<ProjectSettingsTables>().is_none());
}

fn validate_strict_combat(table: &Table) -> Result<(), String> {
    for (key, value) in table {
        match key.as_str() {
            "max_combo" => {
                if value.as_integer().is_none() {
                    return Err("max_combo: expected an integer".to_string());
                }
            }
            other => return Err(format!("{other}: unknown key.")),
        }
    }
    Ok(())
}

#[test]
fn deferred_project_settings_support_csharp_rust_shared_and_reject_unclaimed_and_conflicts() {
    let mut world = acacia_ecs::World::new();
    let mut registry = SettingsRegistry::new();
    registry.register::<TestConfig>();
    registry.register::<OtherConfig>();
    world.insert_resource(registry);

    let mut combat = Table::new();
    combat.insert("type".to_string(), Value::String("CombatSettings".to_string()));
    combat.insert("max_combo".to_string(), Value::Integer(9));
    combat.insert(SETTINGS_TABLE_ORDER_KEY.to_string(), Value::Array(Vec::new()));

    let report = load_scoped_settings_tables(
        &mut world,
        [SettingsEntry {
            scope: SettingsScope::Project,
            key: "combat".to_string(),
            source: "settings/project/combat.acaciadata".to_string(),
            table: combat.clone(),
        }],
        UnownedProjectSettings::Defer,
    );
    assert!(report.is_success(), "{}", report.summary());
    assert_eq!(world.resource::<PendingProjectSettings>().entries().len(), 1);

    // Unclaimed fails naming file, key, and saying no engine package and no script type reads it.
    let unclaimed = finalize_project_settings(&mut world, &ProjectSettingsClaims::default());
    assert!(!unclaimed.is_success());
    let unclaimed_msg = unclaimed.summary();
    assert!(unclaimed_msg.contains("combat"), "{unclaimed_msg}");
    assert!(
        unclaimed_msg.contains("settings/project/combat.acaciadata"),
        "{unclaimed_msg}"
    );
    assert!(
        unclaimed_msg.contains("no engine package and no script type reads it"),
        "{unclaimed_msg}"
    );

    // Shared C# + Rust claim succeeds and stages into ProjectSettingsTables without metadata.
    let rust_claim = RustProjectSettingsClaim {
        key: "combat",
        type_name: "game::CombatSettings",
        header: "CombatSettings",
        validate: validate_strict_combat,
    };
    let shared = finalize_project_settings(
        &mut world,
        &ProjectSettingsClaims {
            managed: vec![("combat", "CombatSettings")],
            native: vec![rust_claim],
        },
    );
    assert!(shared.is_success(), "{}", shared.summary());
    let tables = world.resource::<ProjectSettingsTables>();
    let staged = tables
        .get(acacia_core::AssetId::from_stable_name("settings://combat"))
        .expect("combat staged");
    let decoded = decode_settings_table(staged).unwrap();
    drop(tables);
    assert_eq!(decoded.get("max_combo"), Some(&Value::Integer(9)));
    assert!(!decoded.contains_key(SETTINGS_TYPE_KEY));
    assert!(!decoded.contains_key(SETTINGS_TABLE_ORDER_KEY));

    // Duplicate Rust claims fail naming both types.
    let dup_rust = finalize_project_settings(
        &mut world,
        &ProjectSettingsClaims {
            managed: vec![],
            native: vec![
                rust_claim,
                RustProjectSettingsClaim {
                    key: "combat",
                    type_name: "other::OtherCombat",
                    header: "OtherCombat",
                    validate: validate_strict_combat,
                },
            ],
        },
    );
    assert!(!dup_rust.is_success());
    assert!(dup_rust.summary().contains("game::CombatSettings"));
    assert!(dup_rust.summary().contains("other::OtherCombat"));

    // Duplicate C# claims fail naming both types.
    let dup_cs = finalize_project_settings(
        &mut world,
        &ProjectSettingsClaims {
            managed: vec![("combat", "CombatA"), ("combat", "CombatB")],
            native: vec![],
        },
    );
    assert!(!dup_cs.is_success());
    assert!(dup_cs.summary().contains("CombatA"));
    assert!(dup_cs.summary().contains("CombatB"));

    // C# claiming an engine key under another class fails naming both.
    let engine_wrong_cs = finalize_project_settings(
        &mut world,
        &ProjectSettingsClaims {
            managed: vec![("test", "WrongTestClass")],
            native: vec![],
        },
    );
    assert!(!engine_wrong_cs.is_success());
    assert!(engine_wrong_cs.summary().contains("TestSettingsAsset"));
    assert!(engine_wrong_cs.summary().contains("WrongTestClass"));

    // C# claiming a C#-less engine key fails naming key and class.
    let engine_no_cs = finalize_project_settings(
        &mut world,
        &ProjectSettingsClaims {
            managed: vec![("other", "RogueOtherClass")],
            native: vec![],
        },
    );
    assert!(!engine_no_cs.is_success());
    assert!(engine_no_cs.summary().contains("other"));
    assert!(engine_no_cs.summary().contains("RogueOtherClass"));

    // Wrong type header on a Rust-only claim is refused naming file and found type.
    let mut wrong_type = combat;
    wrong_type.insert("type".to_string(), Value::String("WrongName".to_string()));
    assert!(
        load_scoped_settings_tables(
            &mut world,
            [SettingsEntry {
                scope: SettingsScope::Project,
                key: "combat".to_string(),
                source: "settings/project/combat.acaciadata".to_string(),
                table: wrong_type,
            }],
            UnownedProjectSettings::Defer,
        )
        .is_success()
    );
    let wrong_type_report = finalize_project_settings(
        &mut world,
        &ProjectSettingsClaims {
            managed: vec![],
            native: vec![rust_claim],
        },
    );
    assert!(!wrong_type_report.is_success());
    assert!(
        wrong_type_report
            .summary()
            .contains("settings/project/combat.acaciadata")
    );
    assert!(wrong_type_report.summary().contains("WrongName"));

    // Unowned player-scope file fails immediately even under Defer and Skip.
    for policy in [UnownedProjectSettings::Defer, UnownedProjectSettings::Skip] {
        let player_report = load_scoped_settings_tables(
            &mut world,
            [SettingsEntry {
                scope: SettingsScope::Player,
                key: "unowned_player".to_string(),
                source: "settings/player/unowned_player.acaciadata".to_string(),
                table: Table::new(),
            }],
            policy,
        );
        assert!(!player_report.is_success());
    }
}

#[cfg(feature = "std")]
include!("order.rs");
