use super::*;

#[test]
fn managed_settings_receive_the_tables_applied_to_the_native_world() {
    let _guard = PRE_CACHE_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    reset_for_test();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("player.acaciadata");
    let data = decode_table(&bake("type = \"PlayerSettings\"\ndefault_width = 1280\n"));
    let settings = [acacia_app::settings::SettingsFile {
        scope: acacia_app::SettingsScope::Player,
        key: "player".into(),
        path: path.clone(),
        data,
    }];
    let mut world = acacia_ecs::World::new();
    let mut registry = acacia_app::SettingsRegistry::new();
    registry.register::<acacia_app::PlayerConfig>();
    world.insert_resource(registry);
    let report = acacia_app::load_scoped_settings_tables(
        &mut world,
        settings
            .iter()
            .map(|file| (file.scope, file.key.clone(), file.data.clone())),
    );
    assert!(report.is_success(), "{}", report.summary());
    assert_eq!(
        world.resource::<acacia_app::PlayerConfig>().default_width,
        1280
    );
    install_test_data_bridge(&mut world, &["PlayerSettings"]);

    // A changed source file must not give C# settings from a different load.
    std::fs::write(&path, "type = \"PlayerSettings\"\ndefault_width = 640\n").unwrap();
    assert_eq!(pre_cache_settings_tables(&mut world, &settings).unwrap(), 1);
    let calls = LOAD_CALLS.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].0,
        acacia_core::AssetId::from_stable_name("settings://player").to_string()
    );
    assert_eq!(
        decode_table(&calls[0].1)["default_width"].as_integer(),
        Some(1280)
    );
}

#[test]
fn managed_settings_decoder_failure_releases_world_scope() {
    let _guard = PRE_CACHE_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    reset_for_test();
    let mut world = acacia_ecs::World::new();
    let mut registry = acacia_app::SettingsRegistry::new();
    registry.register::<acacia_app::PlayerConfig>();
    world.insert_resource(registry);
    install_test_data_bridge(&mut world, &["PlayerSettings"]);
    world.insert_resource(DataDispatcher {
        load: Some(failing_load_fn),
        evict: None,
        reload: None,
    });
    let settings = [acacia_app::settings::SettingsFile {
        scope: acacia_app::SettingsScope::Player,
        key: "player".into(),
        path: "unused.acaciadata".into(),
        data: decode_table(&bake("type = \"PlayerSettings\"\n")),
    }];
    let error = pre_cache_settings_tables(&mut world, &settings).unwrap_err();
    assert!(error.contains("load failed for player"), "{error}");
    assert!(LOAD_CALLS.lock().unwrap().is_empty());
    assert!(acacia_scripting_core::ffi::world_ptr::enter_world(&mut world, |_| ()).is_some());
}
