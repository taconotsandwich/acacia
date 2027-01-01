use acacia_ecs::FrameExecution;

use super::*;

#[test]
fn end_of_frame_and_fixed_update_waits_resume_once_in_every_frame_and_step() {
    const SCRIPT_NAME: &str = "ScriptTestAssembly.FrameWaitScript";

    let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
    crate::retain_managed_pinvoke_exports();
    let scripts_dir = build_managed_reference_scripts();
    let field_map =
        acacia_script_fields::field_map::load_named_field_map(scripts_dir.path()).expect("load wait fixture metadata");
    let layout = field_map.get_by_name(SCRIPT_NAME).expect("frame wait metadata").clone();

    let mut app = acacia_app::App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    crate::package_ffi::register();
    app.add_plugin(acacia_script_cs::ScriptingPlugin);
    app.add_plugin(acacia_input::InputPlugin);
    app.world.insert_resource(field_map);
    // Two fixed steps in every frame.
    let clock = acacia_app::ControlledClock {
        frame_delta: 1.0 / 32.0,
        fixed_delta: Some(1.0 / 64.0),
    };
    clock.install(&mut app).expect("install controlled clock");
    let registry = acacia_node::NodeComponentRegistry::new();
    let load =
        acacia_node::load::components::load_node_file(&mut app.world, &registry, &single_script_node_file(SCRIPT_NAME))
            .expect("load frame wait script");
    let entity = load.root_entities[0];
    crate::managed_scripts::test_support::start_managed_play(&mut app, scripts_dir.path());
    let read = |app: &acacia_app::App, field: &str| script_i32(&app.world, entity, &layout, field);

    for (frame, drawn) in (1..).zip([true, false, false, true, true]) {
        clock.advance(&mut app);
        if drawn {
            app.update();
        } else {
            app.run_frame(FrameExecution::UpdateOnly);
            app.end_unrendered_frame();
        }
        let frame: i32 = frame;
        assert_eq!(read(&app, "LateUpdateCount"), frame);
        assert_eq!(read(&app, "EndOfFrameCount"), frame, "drawn: {drawn}");
        assert_eq!(read(&app, "FixedResumeCount"), 2 * frame, "drawn: {drawn}");
    }
    assert!(read(&app, "FixedUpdateCount") > 0);
    assert_eq!(read(&app, "EarlyEndOfFrames"), 0);
    assert_eq!(read(&app, "LateFixedResumes"), 0);

    assert_eq!(
        crate::teardown_managed_play(&mut app.world).expect("shutdown managed play"),
        1
    );
}
