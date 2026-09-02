use super::*;

fn panic_message(payload: Box<dyn core::any::Any + Send>) -> String {
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| {
            payload
                .downcast_ref::<&str>()
                .map(|message| (*message).into())
        })
        .expect("panic payload is text")
}

#[test]
fn exclusive_callback_context_rejects_its_own_script_row() {
    let mut world = World::new();
    let health_id = register_script::<Health>(&mut world, "test_game::Health");
    let entity = world.spawn();
    attach_value(&mut world, entity, health_id, Health { hp: 7 });
    let seams = ScriptSeams::default();
    let ctx = ScriptCtx::new(
        entity,
        0.0,
        0.0,
        0.0,
        WorldAccess::from_shared(&world),
        &seams,
    )
    .for_instance(health_id);

    let payload = catch_unwind(AssertUnwindSafe(|| {
        let _ = ctx.get::<Health>();
    }))
    .expect_err("callback self-row access must panic");

    assert_eq!(
        panic_message(payload),
        "script callback cannot access its own `test_game::Health` component through ScriptCtx; use callback `self` instead"
    );
}

#[test]
fn declared_callback_context_rejects_its_own_script_row() {
    use acacia_ecs::{Access, WorldAccess};

    let mut world = World::new();
    let health_id = register_script::<Health>(&mut world, "test_game::Health");
    let entity = world.spawn();
    attach_value(&mut world, entity, health_id, Health { hp: 7 });
    let mut access = Access::new();
    access.add_component_write(health_id);
    let seams = ScriptSeams::default();
    let cell = WorldAccess::from_world(&mut world);
    // SAFETY: the world, access, seams, and cell remain live for the context.
    let mut ctx = unsafe {
        ScriptCtx::new_declared(
            entity,
            0.0,
            0.0,
            0.0,
            cell,
            &access,
            &seams,
            "test_game::Health",
            crate::mask::Callback::Update,
        )
    }
    .for_instance(health_id);

    let payload = catch_unwind(AssertUnwindSafe(|| {
        let _ = ctx.get_mut::<Health>();
    }))
    .expect_err("callback self-row access must panic");

    assert_eq!(
        panic_message(payload),
        "script callback cannot access its own `test_game::Health` component through ScriptCtx; use callback `self` instead"
    );
}

// ---- Identity seam: scanned at most once per type --------------------------

#[test]
fn seam_is_scanned_at_most_once_per_type() {
    let mut world = World::new();
    let health_id = register_script::<Health>(&mut world, "test_game::Health");
    world.register_component::<EnginePosition>("EnginePosition");

    let entity = world.spawn();
    attach_value(&mut world, entity, health_id, Health { hp: 1 });
    world.add_component(entity, EnginePosition::default());

    let seams = ScriptSeams::default();
    let mut ctx = ScriptCtx::new(
        entity,
        0.0,
        0.0,
        0.0,
        WorldAccess::from_shared(&world),
        &seams,
    );

    assert_eq!(seams.components().scans(), 0);

    // First resolution of a type scans the registry exactly once, then caches.
    let _ = ctx.get::<Health>();
    assert_eq!(seams.components().scans(), 1);
    let _ = ctx.get::<Health>();
    let _ = ctx.get_mut::<Health>();
    let _ = ctx.has::<Health>();
    assert_eq!(
        seams.components().scans(),
        1,
        "cached type must not re-scan the seam"
    );

    // A distinct type costs exactly one more scan, then also caches.
    let _ = ctx.get::<EnginePosition>();
    assert_eq!(seams.components().scans(), 2);
    let _ = ctx.get::<EnginePosition>();
    assert_eq!(seams.components().scans(), 2);
}
