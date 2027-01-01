use super::*;

#[cfg(all(
    not(target_arch = "wasm32"),
    feature = "acacia-input",
    feature = "input-maps",
    feature = "acacia-audio",
    feature = "acacia-video"
))]
#[path = "lifecycle/input_debugger.rs"]
mod input_debugger;

// The managed frame pump drains audio, video and input first and needs their
// exports: the test Engine is not package-filtered.
#[cfg(all(
    not(target_arch = "wasm32"),
    feature = "acacia-input",
    feature = "input-maps",
    feature = "acacia-audio",
    feature = "acacia-video"
))]
#[path = "lifecycle/frame_waits.rs"]
mod frame_waits;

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
    let field_map = acacia_script_fields::field_map::load_named_field_map(scripts_dir.path())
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
    crate::package_ffi::register();
    app.add_plugin(acacia_script_cs::ScriptingPlugin);
    app.world.insert_resource(field_map);
    let registry = acacia_node::NodeComponentRegistry::new();
    let load = acacia_node::load::components::load_node_file(&mut app.world, &registry, &file)
        .expect("load managed reference lifecycle node");
    let source = load.root_entities[0];
    crate::managed_scripts::test_support::start_managed_play(&mut app, scripts_dir.path());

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
    assert_eq!(managed_reference_handles(&app.world, source), source_handles);
    let clone_attach = attach_pending_managed_scripts_report(&mut app.world);
    assert_eq!(clone_attach.attached, 1);
    assert_eq!(clone_attach.failed, 0);
    let clone_state = managed_reference_script_state(&app.world, clone, &script_layout);
    assert_eq!(clone_state.root, 1);
    assert_eq!(clone_state.observation, COMPLETE_OBSERVATION);
    assert_eq!(clone_state.awake_count, 2);
    assert_eq!(clone_state.generation, source_state.generation);
    assert_ne!(clone_state.gc_handle, 0);
    assert!(
        managed_reference_handles(&app.world, clone)
            .iter()
            .all(|handle| *handle != 0)
    );
    assert_eq!(managed_reference_handles(&app.world, source), source_handles);

    let root_id = acacia_script_fields::ReferenceId::new(1).unwrap();
    let original_payload = app
        .world
        .get_component::<acacia_script_fields::ScriptReferenceTable>(source)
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
        .get_component_mut::<acacia_script_fields::ScriptReferenceTable>(source)
        .unwrap()
        .replace_payload(
            root_id,
            acacia_script_fields::ReferencePayload::new(changed_fixed, original_payload.dynamic().clone()),
        )
        .expect("mutate source reference payload");
    assert_eq!(managed_reference_value(&app.world, source, 1, &reference_layout), 33);
    assert_eq!(managed_reference_value(&app.world, clone, 1, &reference_layout), 11);
    app.world
        .get_component_mut::<acacia_script_fields::ScriptReferenceTable>(source)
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
    let packed = acacia_node::binary::write::write_binary(&text_file).expect("pack managed reference node");
    let packed_file = acacia_node::binary::read::read_binary(&packed).expect("read packed managed reference node");
    assert_eq!(packed_file, text_file);
    assert_eq!(packed_file.nodes[0].refs.len(), 2);
    let round_trip = acacia_node::instantiate_node_file(&mut app.world, &registry, &packed_file, None)
        .expect("instantiate packed managed reference node");
    let packed_entity = round_trip.root_entities[0];
    let packed_before_attach = managed_reference_table_snapshot(&app.world, packed_entity);
    assert_ne!(packed_before_attach.owner, source_snapshot.owner);
    assert_ne!(packed_before_attach.owner, clone_before_attach.owner);
    assert_eq!(packed_before_attach.entries, source_snapshot.entries);
    assert_eq!(managed_reference_handles(&app.world, packed_entity), vec![0, 0]);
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
    let tables_before_reload = entities.map(|entity| managed_reference_table_snapshot(&app.world, entity));
    for entity in entities {
        assert!(
            managed_reference_handles(&app.world, entity)
                .iter()
                .all(|handle| *handle != 0)
        );
    }
    install_managed_reference_collection_probe(&mut app.world, MANAGED_REFERENCE_PROBE_RELOAD);
    let reload = crate::reload_managed_play(&mut app).expect("full managed play reload");
    assert_eq!(reload.mode, acacia_scripting_core::ScriptReloadMode::Full);
    assert_eq!(reload.detached_scripts, 3);
    assert_eq!(reload.reattached_scripts, 3);
    assert_eq!(MANAGED_REFERENCE_COLLECTION_CALLS.load(Ordering::SeqCst), 3);
    assert_eq!(MANAGED_REFERENCE_COLLECTION_ENTRIES.load(Ordering::SeqCst), 6);
    assert!(MANAGED_REFERENCE_COLLECTION_INVARIANT.load(Ordering::SeqCst));

    let states_after_reload = entities.map(|entity| managed_reference_script_state(&app.world, entity, &script_layout));
    let fresh_generation = states_after_reload[0].generation;
    assert_ne!(fresh_generation, source_state.generation);
    for index in 0..entities.len() {
        let state = states_after_reload[index];
        assert_eq!(state.root, 1);
        assert_eq!(state.observation, COMPLETE_OBSERVATION);
        assert_eq!(state.awake_count, states_before_reload[index].awake_count + 1);
        assert_eq!(state.generation, fresh_generation);
        assert_ne!(state.gc_handle, 0);
        assert_eq!(
            managed_reference_table_snapshot(&app.world, entities[index]),
            tables_before_reload[index]
        );
        assert!(
            managed_reference_handles(&app.world, entities[index])
                .iter()
                .all(|handle| *handle != 0)
        );
    }

    install_managed_reference_collection_probe(&mut app.world, MANAGED_REFERENCE_PROBE_TEARDOWN);
    for entity in entities {
        assert!(app.world.despawn(entity));
        assert!(!app.world.despawn(entity));
    }
    assert_eq!(MANAGED_REFERENCE_COLLECTION_CALLS.load(Ordering::SeqCst), 3);
    assert_eq!(MANAGED_REFERENCE_COLLECTION_ENTRIES.load(Ordering::SeqCst), 6);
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

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn managed_two_frame_self_destroy_lifecycle_fires_exact_sequence_and_tears_down() {
    const SCRIPT_NAME: &str = "ScriptTestAssembly.SelfDestroyLifecycleScript";

    let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
    crate::retain_managed_pinvoke_exports();
    let scripts_dir = build_managed_reference_scripts();

    let trace_dir = tempfile::tempdir().expect("temp trace dir");
    let trace_path = trace_dir.path().join("lifecycle.bin");
    let trace_str = trace_path.to_str().expect("UTF-8 trace path").to_owned();

    let mut app = acacia_app::App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_plugin(acacia_node::NodePlugin);
    crate::package_ffi::register();
    app.add_plugin(acacia_script_cs::ScriptingPlugin);
    crate::install_pending_script_attach_pass(&mut app);
    app.add_resource(acacia_ecs::FixedTimestep::with_fixed_delta(1.0 / 60.0));

    let entity = acacia_node::create_node(&mut app.world, acacia_node::NodeDimension::D3);
    let mut authored = acacia_binary::Table::new();
    authored.insert("TracePath".to_string(), acacia_binary::Value::String(trace_str));
    let mut pending = acacia_script_fields::PendingScriptFields::default();
    pending.insert_authored_fields(
        SCRIPT_NAME.to_string(),
        acacia_binary::binary_value::encode_table(&authored).unwrap(),
    );
    acacia_script_fields::PendingScriptFields::register(&mut app.world);
    app.world.add_component(entity, pending);

    crate::managed_scripts::test_support::start_managed_play(&mut app, scripts_dir.path());
    assert!(crate::managed_play_is_loaded(&app.world));
    assert!(
        app.world
            .get_resource::<acacia_script_cs::dispatch::ScriptDispatcher>()
            .is_some_and(|d| d.dispatch_packet.is_some())
    );
    assert!(
        app.world
            .get_resource::<acacia_script_cs::data_dispatch::DataDispatcher>()
            .is_some_and(|d| d.load.is_some() && d.evict.is_some() && d.reload.is_some())
    );
    assert!(
        app.world
            .get_resource::<acacia_script_cs::dispatch::ManagedPlayDispatcher>()
            .is_some()
    );

    let type_id = {
        let field_map = app
            .world
            .resource::<acacia_script_fields::field_map::FieldMapResource>();
        acacia_scripting_core::script_host::ScriptTypeId::from_raw_unchecked(
            field_map
                .get_by_name(SCRIPT_NAME)
                .expect("SelfDestroyLifecycleScript metadata")
                .type_id,
        )
    };

    fn step_fixed(app: &mut acacia_app::App) {
        acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<acacia_app::Time>())
            .advance_seconds_before_schedule(1.0 / 60.0);
        app.world.resource_mut::<acacia_ecs::FixedTimestep>().delta_secs = 1.0 / 60.0;
        app.update();
    }

    step_fixed(&mut app);
    assert!(app.world.is_alive(entity));
    assert!(
        app.world
            .resource::<acacia_scripting_core::ManagedScriptStore>()
            .contains(entity, type_id),
        "self-destroying script must still be attached after frame 1"
    );
    assert_eq!(
        std::fs::read(&trace_path).expect("read frame-1 lifecycle trace"),
        vec![1, 2, 3, 4],
        "expected Awake(1), OnEnable(2), Start(3), Update1(4) after frame 1"
    );

    step_fixed(&mut app);
    assert!(
        !app.world.is_alive(entity),
        "self-destroyed node entity must be despawned after frame 2"
    );
    assert_eq!(
        std::fs::read(&trace_path).expect("read lifecycle trace"),
        vec![1, 2, 3, 4, 5, 6, 7],
        "expected Awake(1), OnEnable(2), Start(3), Update1(4), Update2(5), OnDisable(6), OnDestroy(7)"
    );
    assert!(
        app.world
            .resource::<acacia_scripting_core::ManagedScriptStore>()
            .get(entity, type_id)
            .is_none(),
        "self-destroyed script must leave ManagedScriptStore empty for its entity"
    );
    assert_eq!(
        crate::teardown_managed_play(&mut app.world).expect("teardown managed play"),
        0
    );
    assert!(!crate::managed_play_is_loaded(&app.world));
    assert!(
        app.world
            .get_resource::<acacia_script_cs::dispatch::ScriptDispatcher>()
            .is_some_and(|d| d.dispatch_packet.is_none())
    );
    assert!(
        app.world
            .get_resource::<acacia_script_cs::data_dispatch::DataDispatcher>()
            .is_none()
    );
    assert!(
        app.world
            .get_resource::<acacia_script_cs::dispatch::ManagedPlayDispatcher>()
            .is_none()
    );
    assert!(
        !app.world
            .resource::<acacia_scripting_core::script_type_map::ScriptTypeMap>()
            .registration_set_active()
    );
    assert!(
        !app.world
            .resource::<acacia_scripting_core::ManagedLifecycleRegistry>()
            .registration_set_active()
    );
    assert_eq!(
        app.world
            .get_resource::<acacia_scripting_core::ManagedScriptStore>()
            .map_or(0, |s| s.len()),
        0
    );
}

#[cfg(feature = "input-maps")]
include!("input_lifecycle.rs");
