use super::*;

#[test]
fn input_handler_inspection_follows_the_owned_session_across_reload_and_exit() {
    const SCRIPT_NAME: &str = "ScriptTestAssembly.InputSubscriberScript";
    let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
    crate::retain_managed_pinvoke_exports();
    let scripts_dir = build_managed_reference_scripts();
    let field_map =
        acacia_scripting_core::field_map::load_named_field_map(scripts_dir.path()).unwrap();
    let mut app = acacia_app::App::new();
    app.add_plugin(acacia_script_cs::ScriptingPlugin);
    app.world.insert_resource(field_map);
    app.world.insert_resource(jump_input());
    let registry = acacia_node::NodeComponentRegistry::new();
    acacia_node::load::load_node_file(
        &mut app.world,
        &registry,
        &single_script_node_file(SCRIPT_NAME),
    )
    .unwrap();
    assert!(crate::setup_managed_play(&mut app, scripts_dir.path(), &[]).unwrap());
    let first = crate::managed_input_handlers(&app.world).unwrap();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].owner, SCRIPT_NAME);
    assert_eq!(first[0].event, "Started");
    assert_eq!(first[0].execution_order, 0);
    assert!(first[0].enabled);
    assert_eq!(first[0].user_index, 0);
    assert!(first[0].method.ends_with(".OnJumpStarted"));
    assert!(
        crate::managed_input_handlers(&acacia_ecs::World::new())
            .unwrap()
            .is_empty()
    );
    crate::reload_managed_play(&mut app).unwrap();
    assert_eq!(crate::managed_input_handlers(&app.world).unwrap(), first);
    crate::teardown_managed_play(&mut app.world).unwrap();
    assert!(
        crate::managed_input_handlers(&app.world)
            .unwrap()
            .is_empty()
    );
}
