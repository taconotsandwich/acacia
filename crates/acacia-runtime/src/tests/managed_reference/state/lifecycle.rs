use super::*;

#[cfg(all(
    not(target_arch = "wasm32"),
    feature = "acacia-input",
    feature = "acacia-audio",
    feature = "acacia-video"
))]
#[path = "lifecycle/input_debugger.rs"]
mod input_debugger;

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn managed_reference_lifecycle_survives_clone_reload_and_node_round_trip() {
    use std::sync::atomic::Ordering;

    const SCRIPT_NAME: &str = "ScriptTestAssembly.ReferenceLifecycleScript";
    const REFERENCE_NAME: &str = "ScriptTestAssembly.LifecycleReference";
    const COMPLETE_OBSERVATION: i32 = (1 << 6) - 1;

    let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
    crate::retain_managed_pinvoke_exports();
    let scripts_dir = build_managed_reference_scripts();
    let field_map = acacia_scripting_core::field_map::load_named_field_map(scripts_dir.path())
        .expect("load Weaver-authored ScriptTestAssembly metadata");
    let script_layout = field_map
        .get_by_name(SCRIPT_NAME)
        .expect("ReferenceLifecycleScript metadata")
        .clone();
    let reference_layout = field_map
        .reference_type_by_name(REFERENCE_NAME)
        .expect("LifecycleReference metadata")
        .field_blob
        .clone();
    let file = managed_reference_node_file(&field_map);

    let mut app = acacia_app::App::new();
    app.add_plugin(acacia_script_cs::ScriptingPlugin);
    app.world.insert_resource(field_map);
    let registry = acacia_node::NodeComponentRegistry::new();
    let load = acacia_node::load::load_node_file(&mut app.world, &registry, &file)
        .expect("load managed reference lifecycle node");
    let source = load.root_entities[0];
    assert!(crate::setup_managed_play(&mut app, scripts_dir.path())
        .expect("initialize managed play runtime"));

    let source_state = managed_reference_script_state(&app.world, source, &script_layout);
    assert_eq!(source_state.root, 1);
    assert_eq!(source_state.observation, COMPLETE_OBSERVATION);
    assert_eq!(source_state.awake_count, 1);
    assert_ne!(source_state.generation, 0);
    assert_ne!(source_state.gc_handle, 0);
    let source_snapshot = managed_reference_table_snapshot(&app.world, source);
    assert_eq!(source_snapshot.entries.len(), 2);
    assert_eq!(source_snapshot.entries[0].5, vec![2, 2]);
    assert_eq!(source_snapshot.entries[1].5, vec![1, 1]);
    let source_handles = managed_reference_handles(&app.world, source);
    assert_eq!(source_handles.len(), 2);
    assert!(source_handles.iter().all(|handle| *handle != 0));

    let clone = app
        .world
        .clone_entity_recursive(source, None)
        .expect("clone managed reference entity");
    let clone_before_attach = managed_reference_table_snapshot(&app.world, clone);
    assert_ne!(clone_before_attach.owner, source_snapshot.owner);
    assert_eq!(clone_before_attach.entries, source_snapshot.entries);
    assert_eq!(managed_reference_handles(&app.world, clone), vec![0, 0]);
    assert_eq!(
        managed_reference_handles(&app.world, source),
        source_handles
    );
    let clone_attach = attach_pending_managed_scripts_report(&mut app.world);
    assert_eq!(clone_attach.attached, 1);
    assert_eq!(clone_attach.failed, 0);
    let clone_state = managed_reference_script_state(&app.world, clone, &script_layout);
    assert_eq!(clone_state.root, 1);
    assert_eq!(clone_state.observation, COMPLETE_OBSERVATION);
    assert_eq!(clone_state.awake_count, 2);
    assert_eq!(clone_state.generation, source_state.generation);
    assert_ne!(clone_state.gc_handle, 0);
    assert!(managed_reference_handles(&app.world, clone)
        .iter()
        .all(|handle| *handle != 0));
    assert_eq!(
        managed_reference_handles(&app.world, source),
        source_handles
    );

    let root_id = acacia_scripting_core::ReferenceId::new(1).unwrap();
    let original_payload = app
        .world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(source)
        .unwrap()
        .get(root_id)
        .unwrap()
        .payload()
        .clone();
    let value_field = reference_layout
        .fields
        .iter()
        .find(|field| field.name == "Value")
        .expect("LifecycleReference.Value metadata");
    let mut changed_fixed = original_payload.fixed().to_vec();
    let value_offset = usize::from(value_field.ecs_offset);
    changed_fixed[value_offset..value_offset + 4].copy_from_slice(&33i32.to_le_bytes());
    app.world
        .get_component_mut::<acacia_scripting_core::ScriptReferenceTable>(source)
        .unwrap()
        .replace_payload(
            root_id,
            acacia_scripting_core::ReferencePayload::new(
                changed_fixed,
                original_payload.dynamic().clone(),
            ),
        )
        .expect("mutate source reference payload");
    assert_eq!(
        managed_reference_value(&app.world, source, 1, &reference_layout),
        33
    );
    assert_eq!(
        managed_reference_value(&app.world, clone, 1, &reference_layout),
        11
    );
    app.world
        .get_component_mut::<acacia_scripting_core::ScriptReferenceTable>(source)
        .unwrap()
        .replace_payload(root_id, original_payload)
        .expect("restore source reference payload");

    let saved = acacia_node::save_node(
        &app.world,
        &registry,
        uuid::Uuid::new_v4(),
        "managed-reference-round-trip",
        &[source],
    )
    .expect("save live managed reference node");
    let text = acacia_node::to_toml_string(&saved).expect("serialize managed reference node text");
    let text_file = acacia_node::parse_node_file(&text).expect("parse managed reference node text");
    let packed =
        acacia_node::binary::write_binary(&text_file).expect("pack managed reference node");
    let packed_file =
        acacia_node::binary::read_binary(&packed).expect("read packed managed reference node");
    assert_eq!(packed_file, text_file);
    assert_eq!(packed_file.nodes[0].refs.len(), 2);
    let round_trip =
        acacia_node::instantiate_node_file(&mut app.world, &registry, &packed_file, None)
            .expect("instantiate packed managed reference node");
    let packed_entity = round_trip.root_entities[0];
    let packed_before_attach = managed_reference_table_snapshot(&app.world, packed_entity);
    assert_ne!(packed_before_attach.owner, source_snapshot.owner);
    assert_ne!(packed_before_attach.owner, clone_before_attach.owner);
    assert_eq!(packed_before_attach.entries, source_snapshot.entries);
    assert_eq!(
        managed_reference_handles(&app.world, packed_entity),
        vec![0, 0]
    );
    let packed_attach = attach_pending_managed_scripts_report(&mut app.world);
    assert_eq!(packed_attach.attached, 1);
    assert_eq!(packed_attach.failed, 0);
    let packed_state = managed_reference_script_state(&app.world, packed_entity, &script_layout);
    assert_eq!(packed_state.root, 1);
    assert_eq!(packed_state.observation, COMPLETE_OBSERVATION);
    assert_eq!(packed_state.awake_count, 2);
    assert_eq!(packed_state.generation, source_state.generation);
    assert_ne!(packed_state.gc_handle, 0);

    let entities = [source, clone, packed_entity];
    let states_before_reload =
        entities.map(|entity| managed_reference_script_state(&app.world, entity, &script_layout));
    let tables_before_reload =
        entities.map(|entity| managed_reference_table_snapshot(&app.world, entity));
    for entity in entities {
        assert!(managed_reference_handles(&app.world, entity)
            .iter()
            .all(|handle| *handle != 0));
    }
    install_managed_reference_collection_probe(&mut app.world, MANAGED_REFERENCE_PROBE_RELOAD);
    let reload = crate::reload_managed_play(&mut app).expect("full managed play reload");
    assert_eq!(reload.mode, crate::ManagedPlayScriptReloadMode::Full);
    assert_eq!(reload.detached_scripts, 3);
    assert_eq!(reload.reattached_scripts, 3);
    assert_eq!(MANAGED_REFERENCE_COLLECTION_CALLS.load(Ordering::SeqCst), 3);
    assert_eq!(
        MANAGED_REFERENCE_COLLECTION_ENTRIES.load(Ordering::SeqCst),
        6
    );
    assert!(MANAGED_REFERENCE_COLLECTION_INVARIANT.load(Ordering::SeqCst));

    let states_after_reload =
        entities.map(|entity| managed_reference_script_state(&app.world, entity, &script_layout));
    let fresh_generation = states_after_reload[0].generation;
    assert_ne!(fresh_generation, source_state.generation);
    for index in 0..entities.len() {
        let state = states_after_reload[index];
        assert_eq!(state.root, 1);
        assert_eq!(state.observation, COMPLETE_OBSERVATION);
        assert_eq!(
            state.awake_count,
            states_before_reload[index].awake_count + 1
        );
        assert_eq!(state.generation, fresh_generation);
        assert_ne!(state.gc_handle, 0);
        assert_eq!(
            managed_reference_table_snapshot(&app.world, entities[index]),
            tables_before_reload[index]
        );
        assert!(managed_reference_handles(&app.world, entities[index])
            .iter()
            .all(|handle| *handle != 0));
    }

    install_managed_reference_collection_probe(&mut app.world, MANAGED_REFERENCE_PROBE_TEARDOWN);
    for entity in entities {
        assert!(app.world.despawn(entity));
        assert!(!app.world.despawn(entity));
    }
    assert_eq!(MANAGED_REFERENCE_COLLECTION_CALLS.load(Ordering::SeqCst), 3);
    assert_eq!(
        MANAGED_REFERENCE_COLLECTION_ENTRIES.load(Ordering::SeqCst),
        6
    );
    assert!(MANAGED_REFERENCE_COLLECTION_INVARIANT.load(Ordering::SeqCst));
    assert_eq!(
        crate::teardown_managed_play(&mut app.world).expect("shutdown managed play runtime"),
        0
    );
    *MANAGED_REFERENCE_COLLECTION_FORWARD
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
    MANAGED_REFERENCE_COLLECTION_MODE.store(0, Ordering::SeqCst);
}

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
    let field_map = acacia_scripting_core::field_map::load_named_field_map(scripts_dir.path())
        .expect("load Weaver-authored ScriptTestAssembly metadata");
    let layout = field_map
        .get_by_name(SCRIPT_NAME)
        .expect("InputSubscriberScript metadata")
        .clone();

    let mut app = acacia_app::App::new();
    app.add_plugin(acacia_script_cs::ScriptingPlugin);
    app.world.insert_resource(field_map);
    app.world.insert_resource(jump_input());
    let registry = acacia_node::NodeComponentRegistry::new();
    let load = acacia_node::load::load_node_file(
        &mut app.world,
        &registry,
        &single_script_node_file(SCRIPT_NAME),
    )
    .expect("load input subscriber node");
    let entity = load.root_entities[0];
    assert!(crate::setup_managed_play(&mut app, scripts_dir.path())
        .expect("initialize managed play runtime"));
    assert_eq!(script_i32(&app.world, entity, &layout, "AwakeCount"), 1);

    tap_jump(&mut app.world);
    assert_eq!(script_i32(&app.world, entity, &layout, "JumpStarts"), 1);

    let reload = crate::reload_managed_play(&mut app).expect("full managed play reload");
    assert_eq!(reload.mode, crate::ManagedPlayScriptReloadMode::Full);
    assert_eq!(reload.reattached_scripts, 1);
    assert_eq!(script_i32(&app.world, entity, &layout, "AwakeCount"), 2);

    tap_jump(&mut app.world);
    assert_eq!(script_i32(&app.world, entity, &layout, "JumpStarts"), 2);

    assert_eq!(
        crate::teardown_managed_play(&mut app.world).expect("shutdown managed play runtime"),
        1
    );
}

#[cfg(all(
    not(target_arch = "wasm32"),
    feature = "acacia-input",
    feature = "acacia-audio",
    feature = "acacia-video"
))]
fn jump_input() -> acacia_input::InputResource {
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
        acacia_binary::from_value(table([("maps", table([("Gameplay", gameplay)]))]))
            .expect("decode jump input asset");
    let mut input = acacia_input::InputResource::new();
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
    input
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
        let input = world.resource_mut::<acacia_input::InputResource>();
        input.drive_keyboard_held(held);
        input.resolve_current_raw_state(1.0 / 60.0);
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
            format_version: 1,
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
    layout: &acacia_scripting_core::field_map::FieldBlobEntry,
    field: &str,
) -> i32 {
    let store = world.resource::<acacia_scripting_core::ManagedScriptStore>();
    let entry = store
        .get(entity, acacia_scripting_core::ScriptTypeId(layout.type_id))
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
    let field_map = acacia_scripting_core::field_map::load_named_field_map(scripts_dir.path())
        .expect("load input fixture metadata");
    let layout = field_map
        .get_by_name(SCRIPT_NAME)
        .expect("scheme subscriber metadata")
        .clone();

    let mut app = acacia_app::App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_plugin(acacia_script_cs::ScriptingPlugin);
    let mut input = jump_input();
    // Project settings declare the schemes. Each needs only the queued
    // keyboard, so a manual choice stays available and a key press selects
    // the first.
    input.action_maps.schemes = [
        ("keyboard_mouse", true),
        ("gamepad", false),
        ("touch", false),
    ]
    .into_iter()
    .map(|(name, default)| acacia_input::mapping::ControlScheme {
        name: name.to_string(),
        requires: vec!["Keyboard".to_string()],
        default,
    })
    .collect();
    let queue = acacia_input::injection::InputQueue::install(&mut input);
    app.world.insert_resource(input);
    app.add_plugin(acacia_input::InputPlugin);
    app.world.insert_resource(field_map);
    let registry = acacia_node::NodeComponentRegistry::new();
    let load = acacia_node::load::load_node_file(
        &mut app.world,
        &registry,
        &single_script_node_file(SCRIPT_NAME),
    )
    .expect("load scheme subscriber");
    let entity = load.root_entities[0];
    assert!(
        crate::setup_managed_play(&mut app, scripts_dir.path()).expect("initialize managed play")
    );

    app.update();
    assert_eq!(script_i32(&app.world, entity, &layout, "UpdateCount"), 1);
    assert_eq!(script_i32(&app.world, entity, &layout, "Trace"), 0);

    let mut pending = acacia_input::injection::PendingInput::default();
    pending.queue_key("Space", true);
    queue.queue(&pending, [0.0, 0.0], false);
    app.update();
    // The poll precedes the dispatch. Frame 1's Update changes arrive before
    // this frame's action; frame 2's poll and event-handler changes wait.
    assert_eq!(script_i32(&app.world, entity, &layout, "Trace"), 124);

    app.update();
    // Frame 2's changes in the order they were made: the poll's keyboard
    // switch, then the event handler's.
    assert_eq!(script_i32(&app.world, entity, &layout, "Trace"), 12431);
    app.update();
    assert_eq!(script_i32(&app.world, entity, &layout, "Trace"), 12431);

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
    let field_map = acacia_scripting_core::field_map::load_named_field_map(scripts_dir.path())
        .expect("load input fixture metadata");
    let layout = field_map
        .get_by_name(SCRIPT_NAME)
        .expect("input timing metadata")
        .clone();

    let mut app = acacia_app::App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_plugin(acacia_script_cs::ScriptingPlugin);
    let mut input = jump_input();
    let queue = acacia_input::injection::InputQueue::install(&mut input);
    app.world.insert_resource(input);
    app.add_plugin(acacia_input::InputPlugin);
    app.world.insert_resource(field_map);
    let registry = acacia_node::NodeComponentRegistry::new();
    let load = acacia_node::load::load_node_file(
        &mut app.world,
        &registry,
        &single_script_node_file(SCRIPT_NAME),
    )
    .expect("load input timing script");
    let entity = load.root_entities[0];
    assert!(
        crate::setup_managed_play(&mut app, scripts_dir.path()).expect("initialize managed play")
    );

    app.update();
    assert_eq!(script_i32(&app.world, entity, &layout, "UpdateCount"), 1);

    let mut pending = acacia_input::injection::PendingInput::default();
    pending.queue_key("Space", true);
    queue.queue(&pending, [0.0, 0.0], false);
    app.update();
    // The press polled this frame reaches the handler in the same frame,
    // after the previous frame's Update and before this frame's.
    assert_eq!(script_i32(&app.world, entity, &layout, "JumpStarts"), 1);
    assert_eq!(
        script_i32(&app.world, entity, &layout, "UpdatesBeforeJump"),
        1
    );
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
    let field_map = acacia_scripting_core::field_map::load_named_field_map(scripts_dir.path())
        .expect("load input fixture metadata");
    let layout = field_map
        .get_by_name(SCRIPT_NAME)
        .expect("input fixed-step metadata")
        .clone();

    let mut app = acacia_app::App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_plugin(acacia_script_cs::ScriptingPlugin);
    let mut input = jump_input();
    let queue = acacia_input::injection::InputQueue::install(&mut input);
    app.world.insert_resource(input);
    app.add_plugin(acacia_input::InputPlugin);
    app.world.insert_resource(field_map);
    // Two fixed steps in every frame.
    let clock = acacia_app::ControlledClock {
        frame_delta_secs: 1.0 / 32.0,
        fixed_delta_secs: Some(1.0 / 64.0),
    };
    clock.install(&mut app).expect("install controlled clock");
    let registry = acacia_node::NodeComponentRegistry::new();
    let load = acacia_node::load::load_node_file(
        &mut app.world,
        &registry,
        &single_script_node_file(SCRIPT_NAME),
    )
    .expect("load input fixed-step script");
    let entity = load.root_entities[0];
    assert!(
        crate::setup_managed_play(&mut app, scripts_dir.path()).expect("initialize managed play")
    );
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
