use acacia_app::MinimalPlugins;
use acacia_app::engine::LaunchValuesState;
use acacia_app::script::LaunchValues;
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

#[test]
fn declared_script_reads_a_launch_value_and_publishes_one() {
    let mut app = fixture_app();
    app.add_resource(crate::launch_values([("ACACIA_TEST_MODE".into(), "fast".into())], []).unwrap());
    app.add_plugins(MinimalPlugins);

    wire_native_rust_scripts(&mut app).expect("LaunchValues declared access should resolve");
    PendingScriptFields::register(&mut app.world);
    author(&mut app, "acacia_runtime::LaunchReporter", &[]);
    run_native_boot_attach(&mut app).expect("the launch-reporting script should attach");

    app.run_once();

    let published = LaunchValuesState::of_mut(app.world.resource_mut::<LaunchValues>()).drain_published();
    assert_eq!(
        published.map(|value| value.to_string()).collect::<Vec<_>>(),
        ["acacia:published test.reported=fast"]
    );
}
