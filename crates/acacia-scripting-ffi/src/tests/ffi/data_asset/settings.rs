use super::*;

#[test]
fn managed_settings_receive_the_tables_applied_to_the_native_world() {
    let _guard = PRE_CACHE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    reset_for_test();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("player.acaciadata");
    let data = decode_table(&bake("type = \"acacia.app.playersettings\"\ndefault_width = 1280\n"));
    let settings = [acacia_app::SettingsEntry {
        scope: acacia_app::SettingsScope::Player,
        key: "player".into(),
        source: path.display().to_string(),
        table: data,
    }];
    let mut world = acacia_ecs::World::new();
    let mut registry = acacia_app::SettingsRegistry::new();
    registry.register::<acacia_app::PlayerSettings>();
    world.insert_resource(registry);
    let report = acacia_app::load_scoped_settings_tables(
        &mut world,
        settings.clone(),
        acacia_app::UnownedProjectSettings::Reject,
    );
    assert!(report.is_success(), "{}", report.summary());
    assert_eq!(world.resource::<acacia_app::PlayerSettings>().default_width, 1280);
    install_test_data_bridge(&mut world, &["acacia.app.playersettings"]);

    // A changed source file must not give C# settings from a different load.
    std::fs::write(&path, "type = \"acacia.app.playersettings\"\ndefault_width = 640\n").unwrap();
    assert_eq!(pre_cache_settings_tables(&mut world, &settings, &[]).unwrap(), 1);
    let calls = LOAD_CALLS.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].0,
        acacia_core::AssetId::from_stable_name("settings://player").to_string()
    );
    assert_eq!(decode_table(&calls[0].1)["default_width"].as_integer(), Some(1280));
}

#[test]
fn managed_settings_decoder_failure_releases_world_scope() {
    let _guard = PRE_CACHE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    reset_for_test();
    let mut world = acacia_ecs::World::new();
    let mut registry = acacia_app::SettingsRegistry::new();
    registry.register::<acacia_app::PlayerSettings>();
    world.insert_resource(registry);
    install_test_data_bridge(&mut world, &["acacia.app.playersettings"]);
    world.insert_resource(DataDispatcher {
        load: Some(failing_load_fn),
        evict: None,
        reload: None,
    });
    let settings = [acacia_app::SettingsEntry {
        scope: acacia_app::SettingsScope::Player,
        key: "player".into(),
        source: "unused.acaciadata".into(),
        table: decode_table(&bake("type = \"acacia.app.playersettings\"\n")),
    }];
    let error = pre_cache_settings_tables(&mut world, &settings, &[]).unwrap_err();
    assert!(
        matches!(&error, DataPreCacheError::LoadFailed { identity, .. } if identity == "player"),
        "{error}"
    );
    assert!(LOAD_CALLS.lock().unwrap().is_empty());
    assert!(acacia_scripting_core::ffi::world_ptr::enter_world(&mut world, |_| ()).is_some());
}

#[test]
fn pre_cache_project_settings_missing_dir_is_noop() {
    let _guard = PRE_CACHE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    reset_for_test();

    let dir = tempfile::tempdir().unwrap();
    let mut world = acacia_ecs::World::new();
    // No settings/project/ subdirectory exists under the temp data dir.
    let count = pre_cache_project_settings(&mut world, dir.path(), &[]).unwrap();
    assert_eq!(count, 0);
    assert!(LOAD_CALLS.lock().unwrap().is_empty());
}

#[test]
fn pre_cache_project_settings_caches_under_stable_settings_id() {
    let _guard = PRE_CACHE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    reset_for_test();

    let dir = tempfile::tempdir().unwrap();
    let settings_dir = dir.path().join("settings/player");
    std::fs::create_dir_all(&settings_dir).unwrap();
    std::fs::write(
        settings_dir.join("player.acaciadata"),
        bake("type = \"acacia.app.playersettings\"\ndefault_width = 1280\n"),
    )
    .unwrap();
    // A non-.acaciadata sibling must be ignored.
    std::fs::write(settings_dir.join("notes.txt"), "ignore me").unwrap();

    let mut world = acacia_ecs::World::new();
    let mut registry = acacia_app::SettingsRegistry::new();
    registry.register::<acacia_app::PlayerSettings>();
    world.insert_resource(registry);
    install_test_data_bridge(&mut world, &["acacia.app.playersettings"]);

    let count = pre_cache_project_settings(&mut world, dir.path(), &[]).unwrap();
    assert_eq!(count, 1);

    let calls = LOAD_CALLS.lock().unwrap();
    assert_eq!(calls.len(), 1);
    // Cached under the stable id the managed `ProjectSettings.Get<T>()` looks
    // up -- AssetId::from_stable_name("settings://player").
    assert_eq!(
        calls[0].0,
        acacia_core::AssetId::from_stable_name("settings://player").to_string()
    );
    let table = decode_table(&calls[0].1);
    assert_eq!(table["type"].as_str(), Some("acacia.app.playersettings"));
    assert_eq!(table["default_width"].as_integer(), Some(1280));
}

#[test]
fn pre_cache_project_settings_rejects_scope_mismatch() {
    let _guard = PRE_CACHE_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    reset_for_test();

    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path().join("settings/project");
    std::fs::create_dir_all(&project_dir).unwrap();
    std::fs::write(
        project_dir.join("player.acaciadata"),
        bake("type = \"acacia.app.playersettings\"\ndefault_width = 111\n"),
    )
    .unwrap();

    let mut registry = acacia_app::SettingsRegistry::new();
    registry.register::<acacia_app::PlayerSettings>();
    let mut world = acacia_ecs::World::new();
    world.insert_resource(registry);
    install_test_data_bridge(&mut world, &["acacia.app.playersettings"]);

    let error = pre_cache_project_settings(&mut world, dir.path(), &[]).unwrap_err();
    assert!(
        matches!(
            &error,
            DataPreCacheError::ScopeMismatch {
                key,
                actual: "project",
                expected: "player",
            } if key == "player"
        ),
        "{error}"
    );
    assert!(LOAD_CALLS.lock().unwrap().is_empty());
}

#[test]
fn managed_settings_get_the_class_name_a_file_leaves_out() {
    let _guard = PRE_CACHE_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    reset_for_test();
    let mut world = acacia_ecs::World::new();
    let mut registry = acacia_app::SettingsRegistry::new();
    registry.register::<acacia_app::PlayerSettings>();
    registry.register::<acacia_app::ZoneLayerSettings>();
    world.insert_resource(registry);
    install_test_data_bridge(&mut world, &["acacia.app.playersettings"]);
    let settings = [
        acacia_app::SettingsEntry {
            scope: acacia_app::SettingsScope::Player,
            key: "player".into(),
            source: "player.acaciadata".into(),
            table: decode_table(&bake("default_width = 1280\n")),
        },
        acacia_app::SettingsEntry {
            scope: acacia_app::SettingsScope::Project,
            key: "zone_layers".into(),
            source: "zone_layers.acaciadata".into(),
            table: decode_table(&bake("layer_names = \"Default,Water\"\n")),
        },
    ];

    assert_eq!(pre_cache_settings_tables(&mut world, &settings, &[]).unwrap(), 1);

    let calls = LOAD_CALLS.lock().unwrap();
    assert_eq!(calls.len(), 1);
    let table = decode_table(&calls[0].1);
    assert_eq!(table["type"].as_str(), Some("acacia.app.playersettings"));
    assert_eq!(table["default_width"].as_integer(), Some(1280));
}

#[test]
fn managed_settings_reject_a_file_that_names_another_class() {
    let _guard = PRE_CACHE_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    reset_for_test();
    let mut world = acacia_ecs::World::new();
    let mut registry = acacia_app::SettingsRegistry::new();
    registry.register::<acacia_app::PlayerSettings>();
    world.insert_resource(registry);
    install_test_data_bridge(&mut world, &["acacia.app.playersettings", "acacia.app.tagsettings"]);
    let settings = [acacia_app::SettingsEntry {
        scope: acacia_app::SettingsScope::Player,
        key: "player".into(),
        source: "player.acaciadata".into(),
        table: decode_table(&bake("type = \"acacia.app.tagsettings\"\n")),
    }];

    let error = pre_cache_settings_tables(&mut world, &settings, &[]).unwrap_err();
    let DataPreCacheError::InvalidSettingsType { path, source } = &error else {
        panic!("{error}");
    };
    assert_eq!(path.as_os_str(), "player.acaciadata");
    let source = source.to_string();
    assert!(
        source.contains("expected 'acacia.app.playersettings', found 'acacia.app.tagsettings'"),
        "{source}"
    );
    assert!(LOAD_CALLS.lock().unwrap().is_empty());
}

#[test]
fn pre_cache_project_settings_leaves_out_unregistered_classes() {
    let _guard = PRE_CACHE_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    reset_for_test();

    let dir = tempfile::tempdir().unwrap();
    let settings_dir = dir.path().join("settings/player");
    std::fs::create_dir_all(&settings_dir).unwrap();
    std::fs::write(
        settings_dir.join("player.acaciadata"),
        bake("type = \"acacia.app.playersettings\"\ndefault_width = 1280\n"),
    )
    .unwrap();

    let mut registry = acacia_app::SettingsRegistry::new();
    registry.register::<acacia_app::PlayerSettings>();
    let mut world = acacia_ecs::World::new();
    world.insert_resource(registry);
    install_test_data_bridge(&mut world, &[]);

    assert_eq!(pre_cache_project_settings(&mut world, dir.path(), &[]).unwrap(), 0);
    assert!(LOAD_CALLS.lock().unwrap().is_empty());
}

#[test]
fn pre_cache_project_settings_rejects_ambiguous_managed_only_keys() {
    let _guard = PRE_CACHE_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    reset_for_test();

    let dir = tempfile::tempdir().unwrap();
    for scope in ["project", "player"] {
        let settings_dir = dir.path().join("settings").join(scope);
        std::fs::create_dir_all(&settings_dir).unwrap();
        std::fs::write(
            settings_dir.join("custom.acaciadata"),
            bake("type = \"CustomSettings\"\nvalue = 1\n"),
        )
        .unwrap();
    }

    let mut world = acacia_ecs::World::new();
    install_test_data_bridge(&mut world, &["CustomSettings"]);

    let error = pre_cache_project_settings(&mut world, dir.path(), &[]).unwrap_err();
    assert!(
        matches!(&error, DataPreCacheError::DuplicateSettingsKey { key } if key == "custom"),
        "{error}"
    );
    assert!(LOAD_CALLS.lock().unwrap().is_empty());
}

#[test]
fn register_project_settings_enforces_engine_and_duplicate_rules() {
    let _guard = PRE_CACHE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    reset_for_test();

    let mut world = acacia_ecs::World::new();
    let mut registry = acacia_app::SettingsRegistry::new();
    registry.register::<acacia_app::PlayerSettings>();
    registry.register::<acacia_app::ZoneLayerSettings>();
    world.insert_resource(registry);

    let register = |key: &str, ty: &str| {
        // SAFETY: `key` and `ty` are live UTF-8 slices for their exact byte lengths.
        unsafe {
            crate::ffi::data_asset::acacia_data_register_project_settings(
                key.as_ptr(),
                key.len() as i32,
                ty.as_ptr(),
                ty.len() as i32,
            )
        }
    };

    acacia_scripting_core::ffi::world_ptr::enter_world(&mut world, |_| {
        assert_eq!(register("combat", "CombatSettings"), StatusCode::Ok);
        // Same class re-registering is idempotent.
        assert_eq!(register("combat", "CombatSettings"), StatusCode::Ok);
        // Different C# class on same key is refused naming both.
        assert_eq!(register("combat", "OtherCombat"), StatusCode::InvalidArgument);
        let err = acacia_scripting_core::error_buffer::peek_last_error();
        assert!(err.contains("CombatSettings") && err.contains("OtherCombat"), "{err}");

        // Matching engine class succeeds; mismatched engine class fails naming both.
        assert_eq!(register("player", "acacia.app.playersettings"), StatusCode::Ok);
        assert_eq!(register("player", "FakePlayerSettings"), StatusCode::InvalidArgument);
        let err = acacia_scripting_core::error_buffer::peek_last_error();
        assert!(
            err.contains("acacia.app.playersettings") && err.contains("FakePlayerSettings"),
            "{err}"
        );

        // Engine provider with no C# class refuses any C# claim naming key and class.
        assert_eq!(register("zone_layers", "FakeZones"), StatusCode::InvalidArgument);
        let err = acacia_scripting_core::error_buffer::peek_last_error();
        assert!(err.contains("zone_layers") && err.contains("FakeZones"), "{err}");
    })
    .unwrap();
}

#[test]
fn pre_cache_settings_tables_handles_custom_csharp_and_rust_claims_and_strips_order_key() {
    let _guard = PRE_CACHE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    reset_for_test();

    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_app::SettingsRegistry::new());
    install_test_data_bridge(&mut world, &["CombatSettings"]);
    world
        .resource_mut::<acacia_scripting_core::data_store::DataAssetStore>()
        .register_project_settings("combat".into(), "CombatSettings".into())
        .unwrap();

    let mut data = decode_table(&bake("max_combo = 7\n"));
    data.insert(
        acacia_app::settings::SETTINGS_TABLE_ORDER_KEY.into(),
        acacia_binary::Value::Array(Vec::new()),
    );
    let rust_only_claim = acacia_app::RustProjectSettingsClaim {
        key: "rust_only",
        type_name: "game::RustOnlySettings",
        header: "RustOnlySettings",
        validate: |_| Ok(()),
    };
    let settings = [
        acacia_app::SettingsEntry {
            scope: acacia_app::SettingsScope::Project,
            key: "combat".into(),
            source: "settings/project/combat.acaciadata".into(),
            table: data,
        },
        acacia_app::SettingsEntry {
            scope: acacia_app::SettingsScope::Project,
            key: "rust_only".into(),
            source: "settings/project/rust_only.acaciadata".into(),
            table: decode_table(&bake("type = \"RustOnlySettings\"\nvalue = 1\n")),
        },
    ];

    let cached = crate::ffi::data_asset::pre_cache_settings_tables(&mut world, &settings, &[rust_only_claim]).unwrap();
    assert_eq!(cached, 1);
    let calls = LOAD_CALLS.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].0,
        acacia_core::AssetId::from_stable_name("settings://combat").to_string()
    );
    let decoded = decode_table(&calls[0].1);
    assert_eq!(decoded["type"].as_str(), Some("CombatSettings"));
    assert_eq!(decoded["max_combo"].as_integer(), Some(7));
    assert!(!decoded.contains_key(acacia_app::settings::SETTINGS_TABLE_ORDER_KEY));
}
