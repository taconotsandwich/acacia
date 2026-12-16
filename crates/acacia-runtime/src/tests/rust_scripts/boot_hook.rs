use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

use acacia_app::{App, MinimalPlugins};
use acacia_ecs::Name;
use acacia_script_fields::PendingScriptFields;
use acacia_script_rs::script::{ScriptCtx, Update, script};

use crate::{RuntimeConfig, StartupError, TestAppMode, TestAppOptions, project_boot::boot_project};

#[cfg(feature = "application")]
struct BootService(usize);
#[cfg(feature = "application")]
impl acacia_ecs::Resource for BootService {}

#[cfg(feature = "application")]
#[crate::__private::linkme::distributed_slice(crate::application::APPLICATION_PLUGINS)]
#[linkme(crate = crate::__private::linkme)]
static BOOT_SERVICE: crate::application::ApplicationPlugin = crate::application::ApplicationPlugin {
    name: "boot-service",
    install: |app, info| {
        assert!(info.data_dir.is_absolute());
        app.add_resource(BootService(0));
        crate::NativeScriptHost::expose_resource::<BootService>(app)?;
        Ok(())
    },
};

#[script]
#[derive(Clone, Default)]
struct PackedBootProbe;

impl Update for PackedBootProbe {
    fn update(&mut self, cx: &mut ScriptCtx<'_>) {
        #[cfg(feature = "application")]
        {
            cx.resource_mut::<BootService>().unwrap().0 += 1;
        }
        assert_eq!(cx.get::<Name>().unwrap().0, "prepared before attach");
        cx.get_mut::<Name>().unwrap().0 = "production update".to_owned();
    }
}

fn packed_fixture() -> (tempfile::TempDir, RuntimeConfig, uuid::Uuid) {
    let directory = tempfile::tempdir().unwrap();
    let source = &*format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000061"
name = "packed-test"
format_version = {NODE_FORMAT}
[[node]]
id = "00000000-0000-0000-0000-000000000062"
name = "from packed bytes"
dimension = "3d"
[node.scripts."acacia_runtime::PackedBootProbe"]
"#
    );
    let node = acacia_node::parse_node_file(source).unwrap();
    std::fs::write(
        directory.path().join("startup.bin"),
        acacia_node::binary::write::write_binary(&node).unwrap(),
    )
    .unwrap();
    std::fs::write(
        directory.path().join("catalog.bin"),
        acacia_loader::BinaryCatalog::encode(&[], &[]).unwrap(),
    )
    .unwrap();
    let config = RuntimeConfig {
        startup_world: Some("worlds/startup.acacia".to_owned()),
        startup_node_bin: Some("startup.bin".to_owned()),
        engine_packages: vec!["acacia-core".to_owned(), "acacia-script-rs".to_owned()],
        ..RuntimeConfig::default()
    };
    (directory, config, node.nodes[0].id)
}

fn app() -> App {
    let mut app = super::fixture_app();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app
}

#[test]
fn packed_player_hook_runs_after_binary_load_and_before_production_script_attach() {
    let (directory, config, node_id) = packed_fixture();
    let mut app = app();
    let options = TestAppOptions {
        mode: TestAppMode::Run,
        software_adapter: None,
        user_root: directory.path().join("user"),
    };
    boot_project(
        &mut app,
        directory.path(),
        config,
        Some(Box::new(|app, info| {
            #[cfg(feature = "acacia-persistence")]
            app.world
                .resource::<acacia_storage::SaveSystem>()
                .write_raw(0, Default::default(), Default::default())
                .unwrap();
            assert_eq!(info.startup_world.as_deref(), Some("worlds/startup.acacia"));
            assert_eq!(info.startup_node_bin.as_deref(), Some("startup.bin"));
            #[cfg(feature = "application")]
            assert_eq!(app.world.resource::<BootService>().0, 0);
            let entity = app.world.lookup_by_id(node_id).unwrap();
            assert!(app.world.get_component::<PendingScriptFields>(entity).is_some());
            app.world.get_component_mut::<Name>(entity).unwrap().0 = "prepared before attach".to_owned();
            Ok(())
        })),
        Some(&options),
    );
    assert!(app.world.get_resource::<StartupError>().is_none());
    #[cfg(feature = "acacia-persistence")]
    assert!(options.user_root.join("saves/slot_0.bin").is_file());
    app.run_once();
    #[cfg(feature = "application")]
    assert_eq!(app.world.resource::<BootService>().0, 1);
    let entity = app.world.lookup_by_id(node_id).unwrap();
    assert_eq!(app.world.get_component::<Name>(entity).unwrap().0, "production update");
    app.shutdown().unwrap();
}

#[test]
fn packed_discovery_keeps_gameplay_scripts_pending_and_hook_failure_is_fatal() {
    #[derive(Debug, PartialEq, Eq)]
    struct FixtureMismatch;
    impl std::fmt::Display for FixtureMismatch {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("fixture mismatch")
        }
    }
    impl std::error::Error for FixtureMismatch {}

    for rejected in [false, true] {
        let (directory, config, node_id) = packed_fixture();
        let mut app = app();
        let options = TestAppOptions {
            mode: TestAppMode::Discover,
            software_adapter: None,
            user_root: directory.path().join("user"),
        };
        boot_project(
            &mut app,
            directory.path(),
            config,
            Some(Box::new(|_, _| {
                if rejected {
                    Err(Box::new(FixtureMismatch))
                } else {
                    Ok(())
                }
            })),
            Some(&options),
        );
        let entity = app.world.lookup_by_id(node_id).unwrap();
        assert!(app.world.get_component::<PendingScriptFields>(entity).is_some());
        let prepared = crate::prepare_app_for_execution(app);
        if rejected {
            let error = prepared.err().expect("rejected hook must fail preparation");
            assert!(
                matches!(
                    error,
                    crate::AppPreparationError::Startup(ref startup)
                        if std::error::Error::source(startup)
                            .and_then(|source| source.downcast_ref::<FixtureMismatch>())
                            == Some(&FixtureMismatch)
                ),
                "unexpected error: {error}"
            );
        } else {
            prepared.unwrap().shutdown().unwrap();
        }
    }
}
