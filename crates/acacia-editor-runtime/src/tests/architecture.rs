#[test]
fn scripting_app_routes_authored_scripts_added_after_startup() {
    crate::initialize_editor_registry();
    use acacia_script_fields::PendingScriptFields;

    let mut app = super::RuntimePlayBackend::build_scripting_app();
    app.run_once();
    app.update();

    app.world
        .register_component::<PendingScriptFields>("PendingScriptFields");
    let entity = app.world.spawn();
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields(
        "Game.Scripts.Spawned".to_owned(),
        acacia_binary::binary_value::encode_table(&acacia_binary::Table::new()).unwrap(),
    );
    app.world.add_component(entity, pending);

    let failure = app
        .update_guarded()
        .expect_err("a late authored script must reach the attachment pass");
    assert!(failure.message.contains("Game.Scripts.Spawned"));
    assert!(
        failure
            .message
            .contains("managed scripting runtime is unavailable")
    );
}
