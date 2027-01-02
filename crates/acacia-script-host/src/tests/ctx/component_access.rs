use super::*;

/// A component type that is registered but never attached, to exercise the
/// "registered, absent" access path.
#[derive(Default, Clone)]
struct Marker;
impl Component for Marker {
    const CLONE: acacia_ecs::ComponentClone<Self> = acacia_ecs::ComponentClone::copy();

    fn name() -> &'static str {
        "test_game::Marker"
    }
}

// ---- Identity and time -----------------------------------------------------

#[test]
fn identity_and_time_accessors_round_trip() {
    let mut world = World::new();
    let entity = world.spawn();
    let seams = ScriptSeams::default();
    let ctx = ScriptCtx::new(entity, 0.016, 0.02, 42.5, WorldAccess::from_shared(&world), &seams)
        .with_unscaled_timing(0.032, 85.0);

    assert_eq!(ctx.entity(), entity);
    assert_eq!(ctx.delta_time(), 0.016);
    assert_eq!(ctx.fixed_delta_time(), 0.02);
    assert_eq!(ctx.elapsed_time(), 42.5);
    assert_eq!(ctx.unscaled_delta_time(), 0.032);
    assert_eq!(ctx.unscaled_elapsed_time(), 85.0);
}

// ---- Components: script struct + engine component, one path ----------------

#[test]
fn get_get_mut_has_over_script_struct_and_engine_component() {
    let mut world = World::new();
    let health_id = register_script::<Health>(&mut world, "test_game::Health");
    let _marker_id = register_script::<Marker>(&mut world, "test_game::Marker");
    world.register_component::<EnginePosition>("EnginePosition");

    let entity = world.spawn();
    let other = world.spawn();
    attach_value(&mut world, entity, health_id, Health { hp: 7 });
    attach_value(&mut world, other, health_id, Health { hp: 100 });
    world.add_component(entity, EnginePosition::default());

    let seams = ScriptSeams::default();
    let mut ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);

    // A script struct, reached through the name seam.
    assert!(ctx.has::<Health>());
    assert_eq!(ctx.get::<Health>().unwrap().hp, 7);
    ctx.get_mut::<Health>().unwrap().hp = 42;
    assert_eq!(ctx.get::<Health>().unwrap().hp, 42);

    // A genuine engine component, reached through the *same* path.
    assert!(ctx.has::<EnginePosition>());
    assert_eq!(ctx.get::<EnginePosition>().unwrap().x, 0.0);
    ctx.get_mut::<EnginePosition>().unwrap().x = 5.0;
    assert_eq!(ctx.get::<EnginePosition>().unwrap().x, 5.0);

    // Other nodes via `get_on` / `get_on_mut`.
    assert_eq!(ctx.get_on::<Health>(other).unwrap().hp, 100);
    ctx.get_on_mut::<Health>(other).unwrap().hp = 1;
    assert_eq!(ctx.get_on::<Health>(other).unwrap().hp, 1);
    // The own-node value is independent of the other node's.
    assert_eq!(ctx.get::<Health>().unwrap().hp, 42);

    // Registered-but-absent: `other` has no engine position.
    assert!(ctx.get_on::<EnginePosition>(other).is_none());
    // Unregistered / absent on own node.
    assert!(!ctx.has::<Marker>());
    assert!(ctx.get::<Marker>().is_none());
}
