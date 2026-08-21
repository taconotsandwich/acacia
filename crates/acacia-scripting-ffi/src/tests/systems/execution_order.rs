use super::fixtures::*;
use super::*;

// ---------------------------------------------------------------------------
// Execution order.
// ---------------------------------------------------------------------------

thread_local! {
    static UPDATE_ORDER: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
}

fn reset_update_order() {
    UPDATE_ORDER.with(|v| v.borrow_mut().clear());
}

fn get_update_order() -> Vec<u64> {
    UPDATE_ORDER.with(|v| v.borrow().clone())
}

fn hook_update_tracking(gc: u64, _entity: u64, _dt: f32) {
    UPDATE_ORDER.with(|v| v.borrow_mut().push(gc));
    UPDATE_COUNT.with(|c| c.set(c.get() + 1));
}

#[test]
fn script_update_respects_execution_order() {
    clear_world_ptr();
    reset_counts();
    reset_update_order();

    let mut world = setup_world_with_dispatcher();
    HOOK_UPDATE.with(|h| h.set(Some(hook_update_tracking)));

    let type_a = ScriptTypeId(200);
    let type_b = ScriptTypeId(201);

    register_script_type(&mut world, type_a, "TypeA", CallbackMask::ALL);
    world
        .resource_mut::<ScriptTypeMap>()
        .set_execution_order(type_a, 100);

    register_script_type(&mut world, type_b, "TypeB", CallbackMask::ALL);
    world
        .resource_mut::<ScriptTypeMap>()
        .set_execution_order(type_b, -50);

    let e1 = world.spawn();
    add_script(&mut world, e1, type_a, 1000, CallbackMask::ALL, false, true);

    let e2 = world.spawn();
    add_script(&mut world, e2, type_b, 2000, CallbackMask::ALL, false, true);

    script_update(&mut world, 0.016);

    let order = get_update_order();
    assert_eq!(order.len(), 2, "both scripts must get on_update");
    assert_eq!(
        order[0], 2000,
        "TypeB (order=-50) must fire before TypeA (order=100)"
    );
    assert_eq!(
        order[1], 1000,
        "TypeA (order=100) must fire after TypeB (order=-50)"
    );
}

#[test]
fn script_update_respects_global_execution_order_across_entities() {
    clear_world_ptr();
    reset_counts();
    reset_update_order();

    let mut world = setup_world_with_dispatcher();
    HOOK_UPDATE.with(|h| h.set(Some(hook_update_tracking)));

    let order_0 = ScriptTypeId(210);
    let order_100 = ScriptTypeId(211);
    let order_50 = ScriptTypeId(212);

    register_script_type(&mut world, order_0, "Order0", CallbackMask::ALL);
    world
        .resource_mut::<ScriptTypeMap>()
        .set_execution_order(order_0, 0);

    register_script_type(&mut world, order_100, "Order100", CallbackMask::ALL);
    world
        .resource_mut::<ScriptTypeMap>()
        .set_execution_order(order_100, 100);

    register_script_type(&mut world, order_50, "Order50", CallbackMask::ALL);
    world
        .resource_mut::<ScriptTypeMap>()
        .set_execution_order(order_50, 50);

    let e1 = world.spawn();
    add_script(
        &mut world,
        e1,
        order_0,
        1000,
        CallbackMask::ALL,
        false,
        true,
    );
    add_script(
        &mut world,
        e1,
        order_100,
        1100,
        CallbackMask::ALL,
        false,
        true,
    );

    let e2 = world.spawn();
    add_script(
        &mut world,
        e2,
        order_50,
        2000,
        CallbackMask::ALL,
        false,
        true,
    );

    script_update(&mut world, 0.016);

    assert_eq!(
        get_update_order(),
        vec![1000, 2000, 1100],
        "the batch must not order a later script ahead of another entity's earlier script",
    );
}

#[test]
fn script_all_callbacks_fire_with_all_mask() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    let entity = world.spawn();
    let tid = ScriptTypeId(103);
    register_script_type(&mut world, tid, "AllCallbacks", CallbackMask::ALL);
    add_script(
        &mut world,
        entity,
        tid,
        1030,
        CallbackMask::ALL,
        false,
        true,
    );

    script_update(&mut world, 0.016);
    assert_eq!(start_count(), 1, "Start must fire with ALL mask");
    assert_eq!(update_count(), 1, "Update must fire with ALL mask");

    script_fixed_update(&mut world, 0.02);
    assert_eq!(fixed_count(), 1, "FixedUpdate must fire with ALL mask");

    script_late_update(&mut world, 0.016);
    assert_eq!(late_count(), 1, "LateUpdate must fire with ALL mask");
}
