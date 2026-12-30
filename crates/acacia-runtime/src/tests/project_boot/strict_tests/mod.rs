use super::*;

#[test]
fn missing_runtime_data_directory_is_fatal_for_players() {
    let mut app = App::new();

    let project = load_discovered_project(&mut app, None);

    assert!(project.is_none());
    let failure = app.world.resource::<StartupError>();
    assert_eq!(failure.summary(), "runtime data directory not found");
}

#[test]
fn missing_runtime_metadata_is_fatal_for_players() {
    let data_dir = tempfile::tempdir().unwrap();
    std::fs::write(data_dir.path().join("catalog.bin"), b"").unwrap();
    let mut app = App::new();

    let project = load_project_from_data_dir(&mut app, data_dir.path().to_path_buf());

    assert!(project.is_none());
    let failure = app.world.resource::<StartupError>();
    assert!(failure.summary().contains("required file"));
    assert!(failure.summary().contains("runtime.bin"));
}

#[test]
fn runtime_config_loader_rejects_missing_manifest() {
    let data_dir = tempfile::tempdir().unwrap();

    assert!(RuntimeConfig::load(data_dir.path()).is_err());
}

#[test]
fn runtime_config_without_startup_world_remains_valid() {
    let data_dir = tempfile::tempdir().unwrap();
    let mut app = App::new();

    let result = load_startup_node(&mut app, data_dir.path(), &RuntimeConfig::default());

    assert!(result.is_ok());
    assert!(app.world.get_resource::<StartupError>().is_none());
}

#[cfg(all(feature = "native-plugin-dylib", not(feature = "native-plugin-embedded")))]
#[test]
fn dylib_product_rejects_embedded_plugin_metadata() {
    let config = RuntimeConfig {
        embedded_native_plugins: vec!["gameplay".to_string()],
        ..RuntimeConfig::default()
    };

    assert_eq!(
        validate_native_plugin_product(&config),
        Err("dylib runtime product cannot boot embedded native plugin metadata".to_string())
    );
}

#[cfg(feature = "native-plugin-embedded")]
#[test]
fn embedded_product_requires_linked_plugins() {
    assert_eq!(
        validate_native_plugin_product(&RuntimeConfig::default()),
        Err("embedded runtime product requires at least one native plugin, found 0".to_string())
    );

    let valid = RuntimeConfig {
        embedded_native_plugins: vec!["gameplay".to_string()],
        ..RuntimeConfig::default()
    };
    assert_eq!(validate_native_plugin_product(&valid), Ok(()));

    let multiple = RuntimeConfig {
        embedded_native_plugins: vec!["gameplay".to_string(), "tools".to_string()],
        ..RuntimeConfig::default()
    };
    assert_eq!(validate_native_plugin_product(&multiple), Ok(()));
}

#[cfg(all(feature = "native-plugin-embedded", not(feature = "native-plugin-dylib")))]
#[test]
fn embedded_product_rejects_dylib_plugin_metadata() {
    let mut native_plugins = std::collections::HashMap::new();
    native_plugins.insert("gameplay".to_string(), "plugins/libgameplay.dylib".to_string());
    let config = RuntimeConfig {
        native_plugins,
        embedded_native_plugins: vec!["gameplay".to_string()],
        ..RuntimeConfig::default()
    };

    assert_eq!(
        validate_native_plugin_product(&config),
        Err("embedded runtime product cannot boot native plugin dylib metadata".to_string())
    );
}

#[cfg(all(feature = "native-plugin-dylib", feature = "native-plugin-embedded"))]
#[test]
fn a_product_with_both_features_boots_linked_plugins_and_libraries() {
    let mut native_plugins = std::collections::HashMap::new();
    native_plugins.insert("fastnoise".to_string(), "plugins/libfastnoise.dylib".to_string());
    let config = RuntimeConfig {
        native_plugins,
        embedded_native_plugins: vec!["gameplay".to_string()],
        ..RuntimeConfig::default()
    };

    assert_eq!(validate_native_plugin_product(&config), Ok(()));
    assert_eq!(
        validate_native_plugin_product(&RuntimeConfig {
            embedded_native_plugins: Vec::new(),
            ..config
        }),
        Err("embedded runtime product requires at least one native plugin, found 0".to_string())
    );
}

#[cfg(not(any(feature = "native-plugin-dylib", feature = "native-plugin-embedded")))]
#[test]
fn pluginless_product_rejects_all_native_plugin_metadata() {
    let config = RuntimeConfig {
        embedded_native_plugins: vec!["gameplay".to_string()],
        ..RuntimeConfig::default()
    };

    assert_eq!(
        validate_native_plugin_product(&config),
        Err("runtime product was built without native plugin support".to_string())
    );
    assert_eq!(validate_native_plugin_product(&RuntimeConfig::default()), Ok(()));
}

#[test]
fn malformed_runtime_metadata_is_fatal_for_players() {
    let data_dir = tempfile::tempdir().unwrap();
    std::fs::write(data_dir.path().join("catalog.bin"), b"").unwrap();
    std::fs::write(data_dir.path().join("runtime.bin"), b"not a binary manifest").unwrap();
    let mut app = App::new();

    boot_project_from_data_dir(&mut app, data_dir.path());

    let failure = app.world.resource::<StartupError>();
    assert!(failure.summary().contains("failed to load runtime metadata"));
}

#[test]
fn malformed_project_settings_are_fatal_for_players() {
    let data_dir = tempfile::tempdir().unwrap();
    std::fs::write(data_dir.path().join("runtime.bin"), encode_minimal_runtime_manifest()).unwrap();
    std::fs::write(
        data_dir.path().join("catalog.bin"),
        acacia_loader::BinaryCatalog::encode(&[], &[]).unwrap(),
    )
    .unwrap();
    let settings_dir = acacia_app::SettingsScope::Project
        .directory(data_dir.path(), None)
        .unwrap();
    std::fs::create_dir_all(&settings_dir).unwrap();
    std::fs::write(settings_dir.join("unknown.acaciadata"), b"not a baked value").unwrap();
    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);

    boot_project_from_data_dir(&mut app, data_dir.path());

    let failure = app.world.resource::<StartupError>();
    assert!(failure.summary().contains("failed to load project settings"));
    assert!(failure.summary().contains("unknown.acaciadata"));
}

#[test]
fn gamma_color_space_is_only_for_compositions_that_draw_nothing_but_ui() {
    let composition = |packages: &[&str]| RuntimeConfig {
        engine_packages: packages.iter().map(|package| package.to_string()).collect(),
        ..RuntimeConfig::default()
    };
    let mut app = App::new();
    app.world.insert_resource(acacia_app::PlayerSettings {
        color_space: acacia_app::ColorSpace::Gamma,
        ..Default::default()
    });

    assert_eq!(
        validate_color_space(&app, &composition(&["acacia-ui", "acacia-window"])),
        Ok(())
    );
    for package in ["acacia-rendering2d", "acacia-rendering3d", "acacia-post"] {
        let error = validate_color_space(&app, &composition(&["acacia-ui", package])).unwrap_err();
        assert!(error.contains(package), "{error}");
    }

    app.world.insert_resource(acacia_app::PlayerSettings::default());
    assert_eq!(
        validate_color_space(&app, &composition(&["acacia-rendering3d"])),
        Ok(())
    );
}

#[cfg(all(
    not(target_arch = "wasm32"),
    feature = "scripting-rs",
    not(feature = "native-plugin-embedded")
))]
mod rust_project_settings_boot {
    use super::*;
    use std::sync::atomic::{AtomicI32, Ordering};

    use acacia_script_rs::script::{Awake, ProjectSettings, ScriptCtx, data, project_settings, script};

    static OBSERVED_RUNTIME_COMBO: AtomicI32 = AtomicI32::new(-1);

    #[data]
    #[project_settings("runtime_combat")]
    #[derive(Debug, PartialEq)]
    struct RuntimeCombatSettings {
        #[field]
        max_combo: i32,
    }

    impl Default for RuntimeCombatSettings {
        fn default() -> Self {
            Self { max_combo: 1 }
        }
    }

    #[script]
    #[derive(Clone, Copy, Debug, Default)]
    struct RuntimeCombatReader;

    impl Awake for RuntimeCombatReader {
        fn awake(&mut self, ctx: &mut ScriptCtx<'_>) {
            let settings = ProjectSettings::get::<RuntimeCombatSettings>(ctx).expect("runtime_combat decodes");
            OBSERVED_RUNTIME_COMBO.store(settings.max_combo, Ordering::SeqCst);
        }
    }

    fn write_startup_world_with_reader(data_dir: &std::path::Path) {
        let mut scripts = acacia_binary::Table::new();
        scripts.insert(
            concat!(env!("CARGO_CRATE_NAME"), "::RuntimeCombatReader").to_string(),
            acacia_binary::Value::Table(acacia_binary::Table::new()),
        );
        let file = acacia_node::NodeFile {
            header: acacia_node::NodeHeader {
                id: "11111111-1111-4111-8111-111111111111".parse().unwrap(),
                name: "RuntimeCombatWorld".to_string(),
                format_version: acacia_node::NODE_FILE_FORMAT,
                settings: acacia_node::NodeSettings::default(),
            },
            nodes: vec![acacia_node::NodeData {
                id: "22222222-2222-4222-8222-222222222222".parse().unwrap(),
                name: "Reader".into(),
                order: 0,
                parent: None,
                dimension: Some("general".into()),
                transform_3d: None,
                transform_2d: None,
                components: acacia_binary::Table::new(),
                scripts,
                refs: acacia_node::SerializedReferenceTable::new(),
                instance: None,
                overrides: None,
            }],
        };
        let bytes = acacia_node::binary::write::write_binary(&file).unwrap();
        let node_rel = "nodes/startup.node.bin";
        let node_path = data_dir.join(node_rel);
        std::fs::create_dir_all(node_path.parent().unwrap()).unwrap();
        std::fs::write(&node_path, bytes).unwrap();

        let manifest = acacia_loader::RuntimeManifest {
            engine_identity: acacia_engine_identity::compiled(),
            project_name: "RuntimeSettingsTest".to_string(),
            save_name: "runtime-settings-test".to_string(),
            startup_world: Some("assets/worlds/startup.acacia".to_string()),
            startup_node_bin: Some(node_rel.to_string()),
            engine_packages: Vec::new(),
            project_settings: vec!["settings/project/runtime_combat.acaciadata".to_string()],
            graphics: acacia_loader::GraphicsManifest {
                device_preference: acacia_core::DevicePreference::Auto,
                software_adapter: acacia_core::SoftwareAdapterPolicy::Forbid,
            },
            max_save_slots: 0,
            persistence_encryption: "none".to_string(),
            persistence_integrity: "none".to_string(),
            persistence_secret_key_env: None,
            embedded_native_plugins: Vec::new(),
            native_plugins: Vec::new(),
            launch: Vec::new(),
            renderers: acacia_loader::RendererManifest::default(),
        };
        std::fs::write(
            data_dir.join("runtime.bin"),
            acacia_loader::binary_manifest::encode(&manifest).unwrap(),
        )
        .unwrap();
        std::fs::write(
            data_dir.join("catalog.bin"),
            acacia_loader::BinaryCatalog::encode(&[], &[]).unwrap(),
        )
        .unwrap();
    }

    fn boot_test_app() -> App {
        let mut app = App::new();
        app.add_plugins(acacia_app::MinimalPlugins);
        app.add_plugin(acacia_loader::AssetLoaderPlugin);
        app.add_plugin(acacia_node::NodePlugin);
        #[cfg(feature = "scripting")]
        app.add_plugin(acacia_script_cs::ScriptingPlugin);
        #[cfg(feature = "acacia-physics3d")]
        app.world
            .register_component::<acacia_physics3d::Rigidbody3D>("Rigidbody3D");
        app
    }

    #[test]
    fn boot_project_loads_rust_project_settings_before_awake_and_rejects_unclaimed() {
        OBSERVED_RUNTIME_COMBO.store(-1, Ordering::SeqCst);
        let data_dir = tempfile::tempdir().unwrap();
        write_startup_world_with_reader(data_dir.path());
        let settings_dir = acacia_app::SettingsScope::Project
            .directory(data_dir.path(), None)
            .unwrap();
        std::fs::create_dir_all(&settings_dir).unwrap();
        let mut combat = acacia_binary::Table::new();
        combat.insert("max_combo".to_string(), acacia_binary::Value::Integer(14));
        std::fs::write(
            settings_dir.join("runtime_combat.acaciadata"),
            acacia_binary::binary_value::encode(&acacia_binary::Value::Table(combat)).unwrap(),
        )
        .unwrap();

        let mut app = boot_test_app();
        boot_project_from_data_dir(&mut app, data_dir.path());

        assert!(
            app.world.get_resource::<StartupError>().is_none(),
            "unexpected boot error: {:?}",
            app.world.get_resource::<StartupError>()
        );
        assert_eq!(OBSERVED_RUNTIME_COMBO.load(Ordering::SeqCst), 14);

        // An unclaimed file in settings/project/ still fails player boot naming file and key.
        let mut typo = acacia_binary::Table::new();
        typo.insert("value".to_string(), acacia_binary::Value::Integer(1));
        std::fs::write(
            settings_dir.join("runtime_typo.acaciadata"),
            acacia_binary::binary_value::encode(&acacia_binary::Value::Table(typo)).unwrap(),
        )
        .unwrap();
        let mut bad_app = boot_test_app();
        boot_project_from_data_dir(&mut bad_app, data_dir.path());
        let failure = bad_app
            .world
            .get_resource::<StartupError>()
            .expect("unclaimed file must fail player boot");
        let summary = failure.summary();
        assert!(summary.contains("runtime_typo"), "{summary}");
        assert!(summary.contains("runtime_typo.acaciadata"), "{summary}");
        assert!(
            summary.contains("no engine package and no script type reads it"),
            "{summary}"
        );
    }
}
