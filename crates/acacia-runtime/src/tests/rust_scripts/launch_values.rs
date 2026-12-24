use acacia_app::engine::LaunchValuesState;
use acacia_app::script::LaunchValues;
use acacia_app::{App, MinimalPlugins};
use acacia_script_fields::PendingScriptFields;
use acacia_script_rs::script::{ScriptCtx, Update, script};

use super::{author, fixture_app, run_native_boot_attach, wire_native_rust_scripts};

#[script(access(resource_write(LaunchValues)))]
#[derive(Clone, Default)]
struct LaunchReporter;

impl Update for LaunchReporter {
    fn update(&mut self, ctx: &mut ScriptCtx) {
        let mut values = ctx
            .resource_mut::<LaunchValues>()
            .expect("the standard host must expose its launch values");
        let mode = values.get("test.mode").unwrap_or("unset").to_owned();
        values.publish("test.reported", mode).unwrap();
    }
}

/// The line [`LaunchReporter`] publishes in an app that has its launch values.
fn reported(mut app: App) -> Vec<String> {
    app.add_plugins(MinimalPlugins);

    wire_native_rust_scripts(&mut app).expect("LaunchValues declared access should resolve");
    PendingScriptFields::register(&mut app.world);
    author(&mut app, "acacia_runtime::LaunchReporter", &[]);
    run_native_boot_attach(&mut app).expect("the launch-reporting script should attach");

    app.run_once();

    LaunchValuesState::of_mut(&mut app.world.resource_mut::<LaunchValues>())
        .drain_published()
        .map(|value| value.to_string())
        .collect()
}

#[test]
fn declared_script_reads_a_launch_value_and_publishes_one() {
    let mut app = fixture_app();
    app.add_resource(crate::launch_values([("ACACIA_TEST_MODE".into(), "fast".into())], []).unwrap());
    assert_eq!(reported(app), ["acacia:published test.reported=fast"]);
}

#[test]
fn a_script_reads_a_launch_value_the_build_packed() {
    let data_dir = tempfile::tempdir().unwrap();
    std::fs::write(
        data_dir.path().join("runtime.bin"),
        crate::project_boot::encode_minimal_runtime_manifest(),
    )
    .unwrap();
    std::fs::write(
        data_dir.path().join("catalog.bin"),
        acacia_loader::BinaryCatalog::encode(&[], &[]).unwrap(),
    )
    .unwrap();
    crate::project_boot::pack_launch_values(data_dir.path(), &[("test.mode", "packed")]);
    let mut app = fixture_app();
    app.add_resource(LaunchValues::default());

    crate::project_boot::load_project(&mut app, Some(data_dir.path().to_owned())).expect("the project should load");

    assert_eq!(reported(app), ["acacia:published test.reported=packed"]);
}
