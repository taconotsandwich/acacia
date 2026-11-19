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
    assert!(
        crate::setup_managed_play(&mut app, scripts_dir.path(), &[])
            .expect("initialize managed play runtime")
    );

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
    assert!(
        managed_reference_handles(&app.world, clone)
            .iter()
            .all(|handle| *handle != 0)
    );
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
        assert!(
            managed_reference_handles(&app.world, entity)
                .iter()
                .all(|handle| *handle != 0)
        );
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

include!("input_lifecycle.rs");
