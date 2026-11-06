use super::fixtures::*;
use super::*;

// ---------------------------------------------------------------------------
// Dispatch behavior.
// ---------------------------------------------------------------------------

#[test]
fn dispatch_phases_noop_without_type_map_and_rebuild_when_map_appears() {
    clear_world_ptr();
    reset_counts();
    let mut world = setup_world_with_dispatcher();
    world.remove_resource::<ScriptTypeMap>();

    script_active_transitions(&mut world);
    script_update(&mut world, 0.016);
    script_fixed_update(&mut world, 0.02);
    script_late_update(&mut world, 0.016);

    assert!(batch_calls().is_empty());
    assert!(world.get_resource::<ScriptDispatchIndex>().is_none());

    let script_type = ScriptTypeId(990);
    register_script_type(
        &mut world,
        script_type,
        "LateRegistration",
        CallbackMask(CallbackMask::CB_UPDATE),
    );
    let entity = world.spawn();
    add_script(
        &mut world,
        entity,
        script_type,
        9900,
        CallbackMask(CallbackMask::CB_UPDATE),
        true,
        true,
    );
    script_update(&mut world, 0.016);

    assert_eq!(update_count(), 1);
    assert_eq!(world.resource::<ScriptDispatchIndex>().rebuild_count(), 1);
}

#[test]
fn script_update_brackets_all_callbacks_with_one_managed_frame() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    let tid = ScriptTypeId(1);
    register_script_type(
        &mut world,
        tid,
        "Test",
        CallbackMask(CallbackMask::CB_UPDATE),
    );
    let a = world.spawn();
    let b = world.spawn();
    add_script(
        &mut world,
        a,
        tid,
        100,
        CallbackMask(CallbackMask::CB_UPDATE),
        true,
        true,
    );
    add_script(
        &mut world,
        b,
        tid,
        101,
        CallbackMask(CallbackMask::CB_UPDATE),
        true,
        true,
    );

    script_update(&mut world, 0.016);

    assert_eq!(update_count(), 2);
    assert_eq!(callbacks_inside_frame(), 2);
    assert_eq!(frame_begin_count(), 1);
    assert_eq!(frame_end_count(), 1);
    assert_eq!(frame_depth(), 0);
    assert_eq!(
        batch_calls(),
        vec![(PHASE_UPDATE, 2)],
        "two scripts must share ONE managed crossing"
    );
}

#[test]
fn steady_state_makes_one_crossing_per_phase() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    for i in 0..3u64 {
        let tid = ScriptTypeId(900 + i);
        let name = format!("Steady{i}");
        register_script_type(&mut world, tid, &name, CallbackMask::ALL);
        let entity = world.spawn();
        add_script(
            &mut world,
            entity,
            tid,
            9000 + i * 10,
            CallbackMask::ALL,
            true,
            true,
        );
    }

    script_update(&mut world, 0.016);
    script_fixed_update(&mut world, 0.02);
    script_late_update(&mut world, 0.016);

    assert_eq!(
        batch_calls(),
        vec![
            (PHASE_UPDATE, 3),
            (PHASE_FIXED_UPDATE, 3),
            (PHASE_LATE_UPDATE, 3),
        ],
        "steady state is exactly one managed crossing per phase, independent of script count"
    );
    assert_eq!(update_count(), 3);
    assert_eq!(fixed_count(), 3);
    assert_eq!(late_count(), 3);
}

#[test]
fn batch_entries_are_cleared_after_every_crossing() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    let tid = ScriptTypeId(910);
    register_script_type(&mut world, tid, "ClearedEntries", CallbackMask::ALL);
    let entity = world.spawn();
    add_script(&mut world, entity, tid, 9100, CallbackMask::ALL, true, true);

    script_update(&mut world, 0.016);
    assert!(
        world
            .resource::<ScriptDispatchScratch>()
            .phase_entries
            .is_empty(),
        "no stale batch entries may survive past the crossing"
    );

    script_fixed_update(&mut world, 0.02);
    assert!(
        world
            .resource::<ScriptDispatchScratch>()
            .phase_entries
            .is_empty()
    );
}

#[test]
fn script_update_calls_start_then_update() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    let entity = world.spawn();
    let tid = ScriptTypeId(1);
    register_script_type(&mut world, tid, "Test", CallbackMask::ALL);
    add_script(&mut world, entity, tid, 100, CallbackMask::ALL, false, true);

    script_update(&mut world, 0.016);

    assert_eq!(start_count(), 1, "on_start must fire once");
    assert_eq!(update_count(), 1, "on_update must fire once");

    assert!(
        is_script_started(&world, entity, tid),
        "script must be marked started after first update"
    );
}

#[test]
fn active_hierarchy_transition_dispatches_enable_disable_once() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    world.register_component::<acacia_ecs::Disabled>("Disabled");
    let entity = world.spawn();
    let tid = ScriptTypeId(40);
    register_script_type(&mut world, tid, "ActiveTest", CallbackMask::ALL);
    add_script(&mut world, entity, tid, 400, CallbackMask::ALL, true, true);

    script_active_transitions(&mut world);
    assert_eq!(enable_count(), 0, "initial active state is the baseline");
    assert_eq!(disable_count(), 0, "initial active state is the baseline");

    world.set_active(entity, false);
    script_active_transitions(&mut world);
    script_active_transitions(&mut world);
    assert_eq!(disable_count(), 1, "disable fires once on transition");
    assert_eq!(enable_count(), 0);

    world.set_active(entity, true);
    script_active_transitions(&mut world);
    assert_eq!(enable_count(), 1, "enable fires once on transition");
    assert_eq!(disable_count(), 1);
}

#[test]
fn despawn_after_hierarchy_deactivation_does_not_disable_twice() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    world.register_component::<acacia_ecs::Disabled>("Disabled");
    install_script_teardown_observer(&mut world);
    let entity = world.spawn();
    let tid = ScriptTypeId(44);
    register_script_type(&mut world, tid, "DeactivateThenDespawn", CallbackMask::ALL);
    add_script(&mut world, entity, tid, 440, CallbackMask::ALL, true, true);

    script_active_transitions(&mut world);
    world.set_active(entity, false);
    script_active_transitions(&mut world);
    assert_eq!(disable_count(), 1);
    assert!(
        !world
            .resource::<ManagedScriptStore>()
            .get(entity, tid)
            .unwrap()
            .is_lifecycle_active()
    );

    assert!(world.despawn(entity));
    assert_eq!(disable_count(), 1);
    assert!(!world.resource::<ManagedScriptStore>().contains(entity, tid));
}

#[test]
fn active_transitions_steady_state_makes_no_managed_crossings() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    world.register_component::<acacia_ecs::Disabled>("Disabled");
    let entity = world.spawn();
    let tid = ScriptTypeId(41);
    register_script_type(&mut world, tid, "ActiveSteady", CallbackMask::ALL);
    add_script(&mut world, entity, tid, 410, CallbackMask::ALL, true, true);

    // Baseline pass plus two steady-state passes: no transition fires, so the
    // managed frame guard must never be entered.
    script_active_transitions(&mut world);
    script_active_transitions(&mut world);
    script_active_transitions(&mut world);
    assert_eq!(
        frame_begin_count(),
        0,
        "steady-state active transitions must make zero managed crossings"
    );

    // A real transition dispatches through the lifecycle event graph without
    // explicit BeginFrame or EndFrame controls.
    world.set_active(entity, false);
    script_active_transitions(&mut world);
    assert_eq!(disable_count(), 1);
    assert_eq!(frame_begin_count(), 0);
    assert_eq!(frame_end_count(), 0);
    assert_eq!(callbacks_inside_frame(), 0);
}

#[test]
fn active_transitions_steady_state_does_not_mark_script_slots_changed() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    world.register_component::<acacia_ecs::Disabled>("Disabled");
    let entity = world.spawn();
    let tid = ScriptTypeId(42);
    register_script_type(&mut world, tid, "ActiveUnchanged", CallbackMask::ALL);
    add_script(&mut world, entity, tid, 420, CallbackMask::ALL, true, true);

    script_active_transitions(&mut world);
    let topology_revision = world.resource::<ManagedScriptStore>().topology_revision();
    script_active_transitions(&mut world);

    assert_eq!(
        world.resource::<ManagedScriptStore>().topology_revision(),
        topology_revision
    );
}

#[test]
fn component_enable_bits_gate_each_script_and_defer_inactive_lifecycle() {
    clear_world_ptr();
    reset_counts();
    let mut world = setup_world_with_dispatcher();
    world.register_component::<acacia_ecs::Disabled>("Disabled");
    let entity = world.spawn();
    let first = ScriptTypeId(50);
    let second = ScriptTypeId(51);
    for tid in [first, second] {
        register_script_type(
            &mut world,
            tid,
            &format!("Script{}", tid.0),
            CallbackMask::ALL,
        );
        add_script(
            &mut world,
            entity,
            tid,
            tid.0,
            CallbackMask::ALL,
            true,
            true,
        );
    }
    script_active_transitions(&mut world);
    let id = acacia_scripting_core::managed_component::component_id(&world, first).unwrap();
    world.set_instance_enabled_by_id(entity, id, 0, false);
    script_active_transitions(&mut world);
    script_active_transitions(&mut world);
    script_update(&mut world, 0.016);
    assert_eq!(disable_count(), 1);
    assert_eq!(update_count(), 1);
    assert_eq!(enable_count(), 0);

    world.set_active(entity, false);
    script_active_transitions(&mut world);
    assert_eq!(disable_count(), 2);
    world.set_instance_enabled_by_id(entity, id, 0, true);
    script_active_transitions(&mut world);
    assert_eq!(enable_count(), 0);
    world.set_active(entity, true);
    script_active_transitions(&mut world);
    script_active_transitions(&mut world);
    assert_eq!(enable_count(), 2);
    script_update(&mut world, 0.016);
    assert_eq!(update_count(), 3);
}
