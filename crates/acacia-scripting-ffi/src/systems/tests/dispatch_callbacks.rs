use super::fixtures::*;
use super::*;

#[test]
fn first_dispatch_bootstraps_preexisting_slots_once() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    let entity = world.spawn();
    let tid = ScriptTypeId(43);
    register_script_type(
        &mut world,
        tid,
        "Bootstrap",
        CallbackMask(CallbackMask::CB_UPDATE),
    );
    add_script(
        &mut world,
        entity,
        tid,
        430,
        CallbackMask(CallbackMask::CB_UPDATE),
        true,
        true,
    );
    assert!(world.get_resource::<ScriptDispatchIndex>().is_none());

    script_update(&mut world, 0.016);
    script_fixed_update(&mut world, 0.016);
    script_late_update(&mut world, 0.016);

    let index = world.resource::<ScriptDispatchIndex>();
    assert_eq!(index.len(), 1);
    assert_eq!(index.rebuild_count(), 1);
    assert_eq!(index.metadata_sync_count(), 0);
    assert_eq!(update_count(), 1);
}

#[test]
fn script_update_start_only_fires_once() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    let entity = world.spawn();
    let tid = ScriptTypeId(2);
    register_script_type(&mut world, tid, "Test", CallbackMask::ALL);
    add_script(&mut world, entity, tid, 200, CallbackMask::ALL, false, true);

    script_update(&mut world, 0.016);
    script_update(&mut world, 0.016);

    assert_eq!(
        start_count(),
        1,
        "on_start must fire only once across two frames"
    );
    assert_eq!(update_count(), 2, "on_update must fire each frame");
}

#[test]
fn script_update_skips_disabled_scripts() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    let entity = world.spawn();
    let tid = ScriptTypeId(3);
    register_script_type(&mut world, tid, "Test", CallbackMask::ALL);
    add_script(
        &mut world,
        entity,
        tid,
        300,
        CallbackMask::ALL,
        false,
        false,
    );

    script_update(&mut world, 0.016);

    assert_eq!(start_count(), 0, "disabled script must not call on_start");
    assert_eq!(update_count(), 0, "disabled script must not call on_update");
    assert!(
        !is_script_started(&mut world, entity, tid),
        "disabled script must not be marked started"
    );
}

#[test]
fn script_fixed_update_calls_callback() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    let entity = world.spawn();
    let tid = ScriptTypeId(4);
    register_script_type(&mut world, tid, "Test", CallbackMask::ALL);
    add_script(&mut world, entity, tid, 400, CallbackMask::ALL, true, true);

    script_fixed_update(&mut world, 0.02);

    assert_eq!(fixed_count(), 1);
}

#[test]
fn script_fixed_update_skips_unstarted() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    let entity = world.spawn();
    let tid = ScriptTypeId(5);
    register_script_type(&mut world, tid, "Test", CallbackMask::ALL);
    add_script(&mut world, entity, tid, 500, CallbackMask::ALL, false, true);

    script_fixed_update(&mut world, 0.02);

    assert_eq!(fixed_count(), 0, "fixed update must skip unstarted scripts");
}

#[test]
fn script_late_update_calls_callback() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    let entity = world.spawn();
    let tid = ScriptTypeId(6);
    register_script_type(&mut world, tid, "Test", CallbackMask::ALL);
    add_script(&mut world, entity, tid, 600, CallbackMask::ALL, true, true);

    script_late_update(&mut world, 0.016);

    assert_eq!(late_count(), 1);
}

#[test]
fn script_late_update_noop_when_no_dispatcher() {
    clear_world_ptr();
    reset_counts();
    install_counting_hooks();

    let mut world = World::new();
    world.insert_resource(ScriptDispatcher::new());
    world.insert_resource(ScriptTypeMap::new());
    world.insert_resource(ManagedScriptStore::new());
    let entity = world.spawn();
    let tid = ScriptTypeId(7);
    register_script_type(&mut world, tid, "Test", CallbackMask::ALL);
    add_script(&mut world, entity, tid, 700, CallbackMask::ALL, true, true);

    script_late_update(&mut world, 0.016);

    assert_eq!(
        late_count(),
        0,
        "no dispatch packet callback should not increment counter"
    );
    assert!(
        batch_calls().is_empty(),
        "no crossing may happen without a batch dispatcher"
    );
}

#[test]
fn script_update_multiple_entities() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    let e1 = world.spawn();
    let e2 = world.spawn();
    let tid1 = ScriptTypeId(10);
    let tid2 = ScriptTypeId(11);
    register_script_type(&mut world, tid1, "A", CallbackMask::ALL);
    register_script_type(&mut world, tid2, "B", CallbackMask::ALL);
    add_script(&mut world, e1, tid1, 1000, CallbackMask::ALL, false, true);
    add_script(&mut world, e2, tid2, 1100, CallbackMask::ALL, false, true);

    script_update(&mut world, 0.016);

    assert_eq!(start_count(), 2);
    assert_eq!(update_count(), 2);
}
