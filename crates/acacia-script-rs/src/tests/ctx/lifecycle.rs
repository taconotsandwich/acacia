use super::*;

// ---- Structural commands: destroy callback deferral ------------------------

#[test]
fn destroy_requires_and_uses_callback_deferral() {
    let mut world = World::new();
    let self_entity = world.spawn();

    // Deferred: destroy waits for the flush.
    let victim = world.spawn();
    let _ = script_commands::take_commands();
    script_commands::enter_deferred();
    let seams = ScriptSeams::default();
    {
        let mut ctx = ScriptCtx::new(
            self_entity,
            0.0,
            0.0,
            0.0,
            WorldAccess::from_shared(&world),
            &seams,
        );
        ctx.destroy(victim);
        assert!(ctx.is_alive(victim), "deferred destroy waits for flush");
    }
    assert!(world.is_alive(victim));
    script_commands::flush_core_commands(&mut world);
    script_commands::exit_deferred();
    assert!(!world.is_alive(victim));

    // Callback contexts require the dispatcher's deferred scope.
    let victim2 = world.spawn();
    assert!(!script_commands::is_deferred());
    let seams2 = ScriptSeams::default();
    let result = catch_unwind(AssertUnwindSafe(|| {
        let mut ctx = ScriptCtx::new(
            self_entity,
            0.0,
            0.0,
            0.0,
            WorldAccess::from_shared(&world),
            &seams2,
        );
        ctx.destroy(victim2);
    }));
    assert!(result.is_err());
    assert!(world.is_alive(victim2));
}

// ---- Structural commands: destroy_delayed ----------------------------------

#[test]
fn destroy_delayed_fires_after_delay_and_non_positive_is_immediate() {
    let mut world = World::new();
    let self_entity = world.spawn();
    let delayed = world.spawn();
    let now = world.spawn();

    let seams = ScriptSeams::default();
    script_commands::enter_deferred_for(&mut world);
    {
        let mut ctx = ScriptCtx::new(
            self_entity,
            0.0,
            0.0,
            0.0,
            WorldAccess::from_shared(&world),
            &seams,
        );
        ctx.destroy_delayed(delayed, 0.5);
        assert!(ctx.is_alive(delayed), "alive right after scheduling");
        ctx.destroy_delayed(now, 0.0);
        assert!(
            ctx.is_alive(now),
            "non-positive delay waits for the callback flush"
        );
    }
    script_commands::flush_core_commands(&mut world);
    script_commands::exit_deferred();

    assert!(world.is_alive(delayed));
    assert!(!world.is_alive(now));
    world.tick_delayed_destroys(0.25);
    assert!(world.is_alive(delayed), "timer not yet elapsed");
    world.tick_delayed_destroys(0.30);
    assert!(!world.is_alive(delayed), "timer elapsed -> despawned");
}

#[test]
fn destroy_delayed_covers_a_child_reparented_earlier_in_the_callback() {
    let mut world = World::new();
    register_hierarchy(&mut world);
    let self_entity = world.spawn();
    let root = world.spawn();
    let child = world.spawn();

    let seams = ScriptSeams::default();
    script_commands::enter_deferred_for(&mut world);
    {
        let mut ctx = ScriptCtx::new(
            self_entity,
            0.0,
            0.0,
            0.0,
            WorldAccess::from_shared(&world),
            &seams,
        );
        // The reparent is queued ahead of the destroy, so the subtree the
        // destroy collects at the flush already holds `child`.
        ctx.set_parent(child, root);
        ctx.destroy_delayed(root, 0.5);
    }
    script_commands::flush_core_commands(&mut world);
    script_commands::exit_deferred();

    assert_eq!(world.get_component::<Parent>(child).unwrap().0, root);
    assert!(world.is_alive(root) && world.is_alive(child));
    world.tick_delayed_destroys(0.5);
    assert!(!world.is_alive(root), "root despawned on timer");
    assert!(!world.is_alive(child), "child despawned with its root");
}

#[test]
fn destroy_delayed_non_finite_delay_destroys_at_the_flush() {
    let mut world = World::new();
    let self_entity = world.spawn();
    let nan = world.spawn();
    let forever = world.spawn();

    let seams = ScriptSeams::default();
    script_commands::enter_deferred_for(&mut world);
    {
        let mut ctx = ScriptCtx::new(
            self_entity,
            0.0,
            0.0,
            0.0,
            WorldAccess::from_shared(&world),
            &seams,
        );
        ctx.destroy_delayed(nan, f32::NAN);
        ctx.destroy_delayed(forever, f32::INFINITY);
        assert!(ctx.is_alive(nan), "waits for the callback flush");
    }
    script_commands::flush_core_commands(&mut world);
    script_commands::exit_deferred();

    // Gone at the flush with no tick: a NaN or infinite timer would never fire.
    assert!(!world.is_alive(nan), "NaN delay destroys at the flush");
    assert!(
        !world.is_alive(forever),
        "infinite delay destroys at the flush"
    );
}

// ---- Structural commands: set_enabled --------------------------------------

#[test]
fn set_enabled_toggles_disabled_marker() {
    let mut world = World::new();
    let self_entity = world.spawn();
    let node = world.spawn();

    script_commands::enter_deferred_for(&mut world);

    let seams = ScriptSeams::default();
    {
        let mut ctx = ScriptCtx::new(
            self_entity,
            0.0,
            0.0,
            0.0,
            WorldAccess::from_shared(&world),
            &seams,
        );
        ctx.set_enabled(node, false);
        assert!(ctx.is_alive(node));
    }
    script_commands::flush_core_commands(&mut world);
    assert!(
        world.get_component::<Disabled>(node).is_some(),
        "disabled after set_enabled(false)"
    );

    let seams2 = ScriptSeams::default();
    {
        let mut ctx = ScriptCtx::new(
            self_entity,
            0.0,
            0.0,
            0.0,
            WorldAccess::from_shared(&world),
            &seams2,
        );
        ctx.set_enabled(node, true);
    }
    script_commands::flush_core_commands(&mut world);
    script_commands::exit_deferred();
    assert!(
        world.get_component::<Disabled>(node).is_none(),
        "enabled after set_enabled(true)"
    );
}

// ---- Structural commands: set_script_enabled (self-targeting) --------------

/// Apply the callback barrier.
fn land(world: &mut World) {
    crate::transitions::land_pending_enables(
        world,
        &ScriptSeams::default(),
        crate::invoke::FrameTiming::default(),
    );
}

/// Apply the callback barrier and read the ECS bit.
#[expect(
    clippy::disallowed_methods,
    reason = "the test checks script enable state the lifecycle owns"
)]
fn script_enabled(world: &mut World, entity: Entity, cid: ComponentTypeId) -> bool {
    land(world);
    world.is_instance_enabled_by_id(entity, cid, 0)
}

#[test]
fn set_script_enabled_updates_the_ecs_bit_at_the_callback_barrier() {
    let mut world = World::new();
    let health_id = register_script::<Health>(&mut world, "test_game::Health");
    let entity = world.spawn();
    attach_value(&mut world, entity, health_id, Health { hp: 3 });
    world.insert_resource(NativeScriptStates::new());

    let seams = ScriptSeams::default();
    {
        let mut ctx = ScriptCtx::new(
            entity,
            0.0,
            0.0,
            0.0,
            WorldAccess::from_shared(&world),
            &seams,
        )
        .for_instance(health_id);
        ctx.set_script_enabled(false);
    }
    assert!(
        !script_enabled(&mut world, entity, health_id),
        "the callback barrier applies the ECS enable bit"
    );

    let seams2 = ScriptSeams::default();
    {
        let mut ctx = ScriptCtx::new(
            entity,
            0.0,
            0.0,
            0.0,
            WorldAccess::from_shared(&world),
            &seams2,
        )
        .for_instance(health_id);
        ctx.set_script_enabled(true);
    }
    assert!(script_enabled(&mut world, entity, health_id));
}

#[test]
#[should_panic(expected = "only available inside a script callback dispatch")]
fn set_script_enabled_outside_a_dispatch_panics() {
    let mut world = World::new();
    let entity = world.spawn();
    let seams = ScriptSeams::default();
    // No `for_instance`: nothing names which of the entity's instances `self` is.
    let mut ctx = ScriptCtx::new(
        entity,
        0.0,
        0.0,
        0.0,
        WorldAccess::from_shared(&world),
        &seams,
    );
    ctx.set_script_enabled(false);
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test checks script enable state the lifecycle owns"
)]
fn component_toggle_waits_for_the_barrier_and_only_changes_its_target() {
    let mut world = World::new();
    world.register_component::<EnginePosition>("EnginePosition");
    let entity = world.spawn();
    let other = world.spawn();
    world.add_component(entity, EnginePosition::default());
    world.add_component(other, EnginePosition::default());
    world.insert_resource(NativeScriptStates::new());
    let seams = ScriptSeams::default();
    {
        let mut ctx = ScriptCtx::new(
            entity,
            0.0,
            0.0,
            0.0,
            WorldAccess::from_shared(&world),
            &seams,
        );
        assert!(ctx.set_component_enabled::<EnginePosition>(other, false));
        assert!(!ctx.set_component_enabled::<Health>(other, false));
        assert!(world.is_component_enabled::<EnginePosition>(other));
    }
    land(&mut world);
    assert!(!world.is_component_enabled::<EnginePosition>(other));
    assert!(world.is_component_enabled::<EnginePosition>(entity));
    assert!(world.is_active_in_hierarchy(other));
}
