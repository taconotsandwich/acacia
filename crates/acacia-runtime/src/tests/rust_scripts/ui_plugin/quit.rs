use super::*;
use acacia_app::AppExit;

#[test]
fn a_packaged_script_requests_exit_and_receives_quit_in_the_same_frame() {
    let _fixture_guard = crate::tests::lock_native_plugin_fixture();
    let dylib = build_fixture("script-ui-plugin");
    let mut app = App::new();
    app.add_resource(AppExit::default());
    assert_eq!(app.load_dylib_plugin(&dylib).unwrap(), LIB);
    reset_counters(&app, LIB, RESET);
    wire_native_rust_scripts(&mut app, &[]).unwrap();
    PendingScriptFields::register(&mut app.world);
    author_on_new(&mut app, "script_ui_plugin::ExitDriver");
    run_native_boot_attach(&mut app).unwrap();

    app.run_once();
    assert_eq!(app.world.resource::<AppExit>().exit_code(), Some(7));
    let count = b"script_ui_plugin_quit_count\0";
    assert_eq!(read_counter(&app, LIB, count), 1);

    app.update();
    assert_eq!(app.world.resource::<AppExit>().exit_code(), Some(7));
    assert_eq!(read_counter(&app, LIB, count), 1);
}
