use super::*;
use acacia_app::AppExit;

#[test]
fn a_linked_script_requests_exit_and_receives_quit_in_the_same_frame() {
    let _fixture_guard = super::super::fixtures::lock_fixtures();
    let mut app = super::super::fixture_app();
    app.add_resource(AppExit::default());
    script_fixture::script_ui_plugin_reset();
    wire_native_rust_scripts(&mut app).unwrap();
    PendingScriptFields::register(&mut app.world);
    author_on_new(&mut app, "acacia_runtime::ExitDriver");
    run_native_boot_attach(&mut app).unwrap();

    app.run_once();
    assert_eq!(app.world.resource::<AppExit>().exit_code(), Some(7));
    assert_eq!(script_fixture::script_ui_plugin_quit_count(), 1);

    app.update();
    assert_eq!(app.world.resource::<AppExit>().exit_code(), Some(7));
    assert_eq!(script_fixture::script_ui_plugin_quit_count(), 1);
}
