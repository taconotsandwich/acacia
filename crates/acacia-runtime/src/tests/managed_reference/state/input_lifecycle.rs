// Input callbacks are pumped by `InvokeSwapEvents`, whose audio and video drains
// run before actions and need their exports: the test Engine is not package-filtered.
#[cfg(all(
    not(target_arch = "wasm32"),
    feature = "acacia-input",
    feature = "acacia-audio",
    feature = "acacia-video"
))]
#[test]
fn reloaded_script_subscribes_again_from_awake() {
    const SCRIPT_NAME: &str = "ScriptTestAssembly.InputSubscriberScript";

    let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
    crate::retain_managed_pinvoke_exports();
    let scripts_dir = build_managed_reference_scripts();
    let field_map = acacia_script_fields::field_map::load_named_field_map(scripts_dir.path())
        .expect("load Weaver-authored ScriptTestAssembly metadata");
    let layout = field_map
        .get_by_name(SCRIPT_NAME)
        .expect("InputSubscriberScript metadata")
        .clone();

    let mut app = acacia_app::App::new();
    crate::package_ffi::register();
    app.add_plugin(acacia_script_cs::ScriptingPlugin);
    app.world.insert_resource(field_map);
    app.world.insert_resource(jump_input());
    let registry = acacia_node::NodeComponentRegistry::new();
    let load =
        acacia_node::load::components::load_node_file(&mut app.world, &registry, &single_script_node_file(SCRIPT_NAME))
            .expect("load input subscriber node");
    let entity = load.root_entities[0];
    assert!(crate::setup_managed_play(&mut app, scripts_dir.path(), &[]).expect("initialize managed play runtime"));
    assert_eq!(script_i32(&app.world, entity, &layout, "AwakeCount"), 1);

    tap_jump(&mut app.world);
    assert_eq!(script_i32(&app.world, entity, &layout, "JumpStarts"), 1);

    let joined = {
        let input = acacia_input::engine::InputState::of_mut(app.world.resource_mut::<acacia_input::Input>());
        input.set_provider(Box::new(acacia_input::provider::MockProvider::with_keyboard_and_mouse()));
        let user = input.add_user().unwrap();
        input.pair(user, acacia_input::InputDeviceId(1)).unwrap();
        user
    };

    let reload = crate::reload_managed_play(&mut app).expect("full managed play reload");
    assert_eq!(reload.mode, acacia_scripting_core::ScriptReloadMode::Full);
    assert_eq!(reload.reattached_scripts, 1);
    assert_eq!(script_i32(&app.world, entity, &layout, "AwakeCount"), 2);
    assert_eq!(
        acacia_input::engine::InputState::of(&app.world.resource::<acacia_input::Input>())
            .user(joined)
            .unwrap()
            .paired_devices()
            .collect::<Vec<_>>(),
        vec![acacia_input::InputDeviceId(1)]
    );

    tap_jump(&mut app.world);
    assert_eq!(script_i32(&app.world, entity, &layout, "JumpStarts"), 2);

    assert_eq!(
        crate::teardown_managed_play(&mut app.world).expect("shutdown managed play runtime"),
        1
    );
    let input_res = app.world.resource::<acacia_input::Input>();
    let input = acacia_input::engine::InputState::of(&input_res);
    assert_eq!(input.users().count(), 1);
    assert!(input.user(joined).is_err());
    assert_eq!(input.primary().paired_devices().count(), 0);
}

#[cfg(all(
    not(target_arch = "wasm32"),
    feature = "acacia-input",
    feature = "acacia-audio",
    feature = "acacia-video"
))]
fn jump_input() -> acacia_input::Input {
    use acacia_binary::Value;

    fn table<const N: usize>(entries: [(&str, Value); N]) -> Value {
        Value::Table(
            entries
                .into_iter()
                .map(|(key, value)| (key.to_string(), value))
                .collect(),
        )
    }

    // Decoded from a value table: the runtime reaches acacia-input without its
    // authoring feature, so the asset TOML parser is not available here.
    let binding = table([("path", Value::String("Keyboard/Space".to_string()))]);
    let jump = table([
        ("type", Value::String("Button".to_string())),
        ("bindings", Value::Array(vec![binding])),
    ]);
    let gameplay = table([("actions", table([("Jump", jump)]))]);
    let config: acacia_input::config::InputConfig =
        acacia_binary::from_value(table([("maps", table([("Gameplay", gameplay)]))])).expect("decode jump input asset");
    let mut input = acacia_input::engine::InputState::new();
    let prepared = input
        .prepare_asset_maps("lifecycle-jump", &config)
        .expect("build jump input");
    input.apply_prepared_asset_maps(prepared);
    input
        .primary_mut()
        .context_stack
        .push(acacia_input::InputContextDescriptor {
            name: "Gameplay".to_string(),
            priority: 0,
            map: "Gameplay".to_string(),
            blocking: acacia_input::InputBlocking::None,
        })
        .expect("push gameplay context");
    input.into_input()
}

/// Presses and releases Space over two frames, pumping managed events after each.
#[cfg(all(
    not(target_arch = "wasm32"),
    feature = "acacia-input",
    feature = "acacia-audio",
    feature = "acacia-video"
))]
fn tap_jump(world: &mut acacia_ecs::World) {
    for held in [&["Space"][..], &[][..]] {
        let mut events = world
            .remove_resource::<acacia_events::EngineEventQueue>()
            .unwrap_or_default();
        events.begin_frame();
        let input = acacia_input::engine::InputState::of_mut(world.resource_mut::<acacia_input::Input>());
        input.drive_keyboard_held(held);
        input.resolve_current_raw_state(1.0 / 60.0);
        input.publish_pending_engine_events(&mut events);
        world.insert_resource(events);
        acacia_script_cs::systems::script_swap_events(world);
    }
}

#[cfg(all(
    not(target_arch = "wasm32"),
    feature = "acacia-input",
    feature = "acacia-audio",
    feature = "acacia-video"
))]
fn single_script_node_file(script_name: &str) -> acacia_node::file::NodeFile {
    let mut scripts = acacia_binary::Table::new();
    scripts.insert(
        script_name.to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    acacia_node::file::NodeFile {
        header: acacia_node::file::NodeHeader {
            id: uuid::Uuid::new_v4(),
            name: "input-subscriber".to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: acacia_node::file::NodeSettings::default(),
        },
        nodes: vec![acacia_node::file::NodeData {
            id: uuid::Uuid::new_v4(),
            name: "InputSubscriber".into(),
            order: 0,
            parent: None,
            dimension: Some("general".into()),
            transform_3d: None,
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts,
            refs: acacia_node::file::SerializedReferenceTable::new(),
            instance: None,
            overrides: None,
        }],
    }
}

#[cfg(all(
    not(target_arch = "wasm32"),
    feature = "acacia-input",
    feature = "acacia-audio",
    feature = "acacia-video"
))]
fn script_i32(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    layout: &acacia_script_fields::field_map::FieldBlobEntry,
    field: &str,
) -> i32 {
    let store = world.resource::<acacia_scripting_core::ManagedScriptStore>();
    let entry = store
        .get(entity, acacia_scripting_core::ScriptTypeId::from_raw_unchecked(layout.type_id))
        .expect("managed script storage");
    let offset = usize::from(
        layout
            .fields
            .iter()
            .find(|candidate| candidate.name == field)
            .unwrap_or_else(|| panic!("missing {field} field metadata"))
            .ecs_offset,
    );
    i32::from_le_bytes(entry.fixed_fields()[offset..offset + 4].try_into().unwrap())
}

#[cfg(all(
    not(target_arch = "wasm32"),
    feature = "acacia-input",
    feature = "acacia-audio",
    feature = "acacia-video"
))]
#[test]
fn scheme_changes_dispatch_next_frame_in_order_before_action_callbacks() {
    const SCRIPT_NAME: &str = "ScriptTestAssembly.SchemeSubscriberScript";

    let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
    crate::retain_managed_pinvoke_exports();
    let scripts_dir = build_managed_reference_scripts();
    let field_map =
        acacia_script_fields::field_map::load_named_field_map(scripts_dir.path()).expect("load input fixture metadata");
    let layout = field_map
        .get_by_name(SCRIPT_NAME)
        .expect("scheme subscriber metadata")
        .clone();

    let mut app = acacia_app::App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    crate::package_ffi::register();
    app.add_plugin(acacia_script_cs::ScriptingPlugin);
    let mut input = acacia_input::engine::InputState::from_input(jump_input());
    // Project settings declare the schemes. Each needs only the queued
    // keyboard, so a manual choice stays available and a key press selects
    // the first.
    input.action_maps.schemes = [("keyboard_mouse", true), ("gamepad", false), ("touch", false)]
        .into_iter()
        .map(|(name, default)| acacia_input::engine::control_scheme_new(name, vec!["Keyboard".to_string()], default))
        .collect();
    let queue = acacia_input::injection::InputQueue::install(&mut input);
    app.world.insert_resource(input.into_input());
    app.add_plugin(acacia_input::InputPlugin);
    app.world.insert_resource(field_map);
    let registry = acacia_node::NodeComponentRegistry::new();
    let load =
        acacia_node::load::components::load_node_file(&mut app.world, &registry, &single_script_node_file(SCRIPT_NAME))
            .expect("load scheme subscriber");
    let entity = load.root_entities[0];
    assert!(crate::setup_managed_play(&mut app, scripts_dir.path(), &[]).expect("initialize managed play"));

    app.update();
    assert_eq!(script_i32(&app.world, entity, &layout, "UpdateCount"), 1);
    assert_eq!(script_i32(&app.world, entity, &layout, "Trace"), 0);
    let input = app.world.resource_mut::<acacia_input::Input>();
    let primary = input.primary_user();
    input.set_scheme(primary, "gamepad").unwrap();
    input.set_scheme(primary, "touch").unwrap();

    let mut pending = acacia_input::injection::PendingInput::default();
    pending.queue_key("Space", true);
    queue.queue(&pending, [0.0, 0.0], false);
    app.update();
    // The poll precedes dispatch. The prior frame's native scheme choices
    // arrive before this frame's action; this frame's polled choice waits.
    assert_eq!(script_i32(&app.world, entity, &layout, "Trace"), 124);

    app.update();
    // The keyboard choice from the preceding poll arrives once.
    assert_eq!(script_i32(&app.world, entity, &layout, "Trace"), 1243);
    app.update();
    assert_eq!(script_i32(&app.world, entity, &layout, "Trace"), 1243);

    assert_eq!(
        crate::teardown_managed_play(&mut app.world).expect("shutdown managed play"),
        1
    );
}

#[cfg(all(
    not(target_arch = "wasm32"),
    feature = "acacia-input",
    feature = "acacia-audio",
    feature = "acacia-video"
))]
#[test]
fn action_events_run_after_the_poll_and_before_update() {
    const SCRIPT_NAME: &str = "ScriptTestAssembly.InputTimingScript";

    let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
    crate::retain_managed_pinvoke_exports();
    let scripts_dir = build_managed_reference_scripts();
    let field_map =
        acacia_script_fields::field_map::load_named_field_map(scripts_dir.path()).expect("load input fixture metadata");
    let layout = field_map
        .get_by_name(SCRIPT_NAME)
        .expect("input timing metadata")
        .clone();

    let mut app = acacia_app::App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    crate::package_ffi::register();
    app.add_plugin(acacia_script_cs::ScriptingPlugin);
    let mut input = acacia_input::engine::InputState::from_input(jump_input());
    let queue = acacia_input::injection::InputQueue::install(&mut input);
    app.world.insert_resource(input.into_input());
    app.add_plugin(acacia_input::InputPlugin);
    app.world.insert_resource(field_map);
    let registry = acacia_node::NodeComponentRegistry::new();
    let load =
        acacia_node::load::components::load_node_file(&mut app.world, &registry, &single_script_node_file(SCRIPT_NAME))
            .expect("load input timing script");
    let entity = load.root_entities[0];
    assert!(crate::setup_managed_play(&mut app, scripts_dir.path(), &[]).expect("initialize managed play"));

    app.update();
    assert_eq!(script_i32(&app.world, entity, &layout, "UpdateCount"), 1);

    let mut pending = acacia_input::injection::PendingInput::default();
    pending.queue_key("Space", true);
    queue.queue(&pending, [0.0, 0.0], false);
    app.update();
    // The press polled this frame reaches the handler in the same frame,
    // after the previous frame's Update and before this frame's.
    assert_eq!(script_i32(&app.world, entity, &layout, "JumpStarts"), 1);
    assert_eq!(script_i32(&app.world, entity, &layout, "UpdatesBeforeJump"), 1);
    assert_eq!(script_i32(&app.world, entity, &layout, "UpdateCount"), 2);

    assert_eq!(
        crate::teardown_managed_play(&mut app.world).expect("shutdown managed play"),
        1
    );
}

#[cfg(all(
    not(target_arch = "wasm32"),
    feature = "acacia-input",
    feature = "acacia-audio",
    feature = "acacia-video"
))]
#[test]
fn fixed_step_runs_before_fixed_update_on_every_step() {
    const SCRIPT_NAME: &str = "ScriptTestAssembly.InputFixedStepScript";

    let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
    crate::retain_managed_pinvoke_exports();
    let scripts_dir = build_managed_reference_scripts();
    let field_map =
        acacia_script_fields::field_map::load_named_field_map(scripts_dir.path()).expect("load input fixture metadata");
    let layout = field_map
        .get_by_name(SCRIPT_NAME)
        .expect("input fixed-step metadata")
        .clone();

    let mut app = acacia_app::App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    crate::package_ffi::register();
    app.add_plugin(acacia_script_cs::ScriptingPlugin);
    let mut input = acacia_input::engine::InputState::from_input(jump_input());
    let queue = acacia_input::injection::InputQueue::install(&mut input);
    app.world.insert_resource(input.into_input());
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
            .expect("load input fixed-step script");
    let entity = load.root_entities[0];
    assert!(crate::setup_managed_play(&mut app, scripts_dir.path(), &[]).expect("initialize managed play"));
    let read = |app: &acacia_app::App, field: &str| script_i32(&app.world, entity, &layout, field);

    clock.advance(&mut app);
    app.update();
    // Awake subscribed before the first frame's two steps; Start runs in
    // that frame's Update, so only the handler saw them.
    assert_eq!(read(&app, "StepCount"), 2);
    assert_eq!(read(&app, "FixedUpdateCount"), 0);

    let mut pending = acacia_input::injection::PendingInput::default();
    pending.queue_key("Space", true);
    queue.queue(&pending, [0.0, 0.0], false);
    clock.advance(&mut app);
    app.update();
    // The press polled this frame reaches the first of its two steps only.
    assert_eq!(read(&app, "StepCount"), 4);
    assert_eq!(read(&app, "FixedUpdateCount"), 2);
    assert_eq!(read(&app, "OutOfOrder"), 0);
    assert_eq!(read(&app, "JumpPresses"), 1);
    let tick = app.world.resource::<acacia_ecs::FixedTimestep>().tick_count;
    assert_eq!(read(&app, "LastTick"), i32::try_from(tick).unwrap());

    assert_eq!(
        crate::teardown_managed_play(&mut app.world).expect("shutdown managed play"),
        1
    );
}
