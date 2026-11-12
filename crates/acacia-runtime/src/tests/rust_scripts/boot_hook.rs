use acacia_app::{App, MinimalPlugins};
use acacia_ecs::Name;
use acacia_script_rs::{ScriptCtx, Update, script};
use acacia_scripting_core::PendingScriptFields;

use crate::{
    RuntimeConfig, StartupFailure, TestAppMode, TestAppOptions, project_boot::boot_project,
};

#[cfg(feature = "application")]
struct BootService(usize);
#[cfg(feature = "application")]
impl acacia_ecs::Resource for BootService {}

#[cfg(feature = "application")]
#[crate::application::linkme::distributed_slice(crate::application::APPLICATION_PLUGINS)]
#[linkme(crate = crate::application::linkme)]
static BOOT_SERVICE: crate::application::ApplicationPlugin =
    crate::application::ApplicationPlugin {
        name: "boot-service",
        install: |app, info| {
            assert!(info.data_dir.is_absolute());
            app.add_resource(BootService(0));
            crate::NativeScriptHost::expose_resource::<BootService>(app)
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
    let source = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000061"
name = "packed-test"
format_version = 1
[[node]]
id = "00000000-0000-0000-0000-000000000062"
name = "from packed bytes"
dimension = "3d"
[node.scripts."acacia_runtime::PackedBootProbe"]
"#;
    let node = acacia_node::parse_node_file(source).unwrap();
    std::fs::write(
        directory.path().join("startup.bin"),
        acacia_node::binary::write_binary(&node).unwrap(),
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
                .resource::<acacia_storage::PersistenceManager>()
                .write_save(0, Default::default(), Default::default())
                .unwrap();
            assert_eq!(info.startup_world.as_deref(), Some("worlds/startup.acacia"));
            assert_eq!(info.startup_node_bin.as_deref(), Some("startup.bin"));
            #[cfg(feature = "application")]
            assert_eq!(app.world.resource::<BootService>().0, 0);
            let entity = app.world.lookup_by_id(node_id).unwrap();
            assert!(
                app.world
                    .get_component::<PendingScriptFields>(entity)
                    .is_some()
            );
            app.world.get_component_mut::<Name>(entity).unwrap().0 =
                "prepared before attach".to_owned();
            Ok(())
        })),
        Some(&options),
    );
    assert!(app.world.get_resource::<StartupFailure>().is_none());
    #[cfg(feature = "acacia-persistence")]
    assert!(options.user_root.join("saves/slot_0.bin").is_file());
    app.run_once();
    #[cfg(feature = "application")]
    assert_eq!(app.world.resource::<BootService>().0, 1);
    let entity = app.world.lookup_by_id(node_id).unwrap();
    assert_eq!(
        app.world.get_component::<Name>(entity).unwrap().0,
        "production update"
    );
    app.shutdown().unwrap();
}

#[test]
fn packed_discovery_keeps_gameplay_scripts_pending_and_hook_failure_is_fatal() {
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
                    Err("fixture mismatch".to_owned())
                } else {
                    Ok(())
                }
            })),
            Some(&options),
        );
        let entity = app.world.lookup_by_id(node_id).unwrap();
        assert!(
            app.world
                .get_component::<PendingScriptFields>(entity)
                .is_some()
        );
        let prepared = crate::prepare_app_for_execution(app);
        if rejected {
            assert!(
                prepared
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("fixture mismatch")
            );
        } else {
            prepared.unwrap().shutdown().unwrap();
        }
    }
}
