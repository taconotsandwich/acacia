use acacia_scripting_core::StatusCode;

#[cfg(not(feature = "std"))]
use crate::test_prelude::*;

use super::*;
use acacia_ecs::IncludeInactive;

#[derive(acacia_ecs::Component)]
struct UnclonablePrototypeComponent;

#[test]
fn instantiate_reserves_now_and_clones_at_flush() {
    let mut world = World::new();
    let health_id = register_script::<Health>(&mut world, "test_game::Health");
    register_hierarchy(&mut world);

    let proto = world.spawn();
    attach_value(&mut world, proto, health_id, Health { hp: 55 });
    let self_entity = world.spawn();

    let _ = script_commands::take_commands();
    script_commands::enter_deferred();

    let seams = ScriptSeams::default();
    let inst;
    {
        let mut ctx = ScriptCtx::new(
            self_entity,
            0.0,
            0.0,
            0.0,
            WorldAccess::from_shared(&world),
            &seams,
        );
        inst = ctx.instantiate(proto).expect("prototype must be clonable");
        assert!(ctx.is_alive(inst));
        assert!(ctx.get_on::<Health>(inst).is_none());
    }

    assert!(world.is_alive(inst));
    assert!(!world.has_component_by_id(inst, health_id));

    script_commands::flush_core_commands(&mut world);
    script_commands::exit_deferred();

    assert!(world.has_component_by_id(inst, health_id));
    let access = WorldAccess::from_shared(&world);
    let row = access.component_row_by_id(inst, health_id).unwrap();
    assert_eq!(row.project(|slot| slot.typed::<Health>().unwrap()).hp, 55);
}

#[test]
fn instantiate_rejects_unclonable_prototype_before_reserving_entity() {
    let mut world = World::new();
    world.register_component::<UnclonablePrototypeComponent>("UnclonablePrototypeComponent");
    let proto = world.spawn();
    world.add_component(proto, UnclonablePrototypeComponent);
    let self_entity = world.spawn();
    let before_entities = world.entities(IncludeInactive).collect::<Vec<_>>();
    let _ = script_commands::take_commands();

    let seams = ScriptSeams::default();
    let result = {
        let mut ctx = ScriptCtx::new(
            self_entity,
            0.0,
            0.0,
            0.0,
            WorldAccess::from_shared(&world),
            &seams,
        );
        ctx.instantiate(proto)
    };

    assert_eq!(result, Err(StatusCode::InvalidArgument));
    assert!(script_commands::take_commands().is_empty());
    assert_eq!(
        world.entities(IncludeInactive).collect::<Vec<_>>(),
        before_entities
    );
    let error = acacia_scripting_core::error_buffer::peek_last_error();
    assert!(error.contains("UnclonablePrototypeComponent"));
    assert!(error.contains("World::register_clonable_component"));
}

#[test]
fn instantiate_rejects_dead_prototype_before_reserving_entity() {
    let mut world = World::new();
    let proto = world.spawn();
    assert!(world.despawn(proto));
    let self_entity = world.spawn();
    let before_entities = world.entities(IncludeInactive).collect::<Vec<_>>();
    let _ = script_commands::take_commands();

    let seams = ScriptSeams::default();
    let result = {
        let mut ctx = ScriptCtx::new(
            self_entity,
            0.0,
            0.0,
            0.0,
            WorldAccess::from_shared(&world),
            &seams,
        );
        ctx.instantiate(proto)
    };

    assert_eq!(result, Err(StatusCode::EntityDead));
    assert!(script_commands::take_commands().is_empty());
    assert_eq!(
        world.entities(IncludeInactive).collect::<Vec<_>>(),
        before_entities
    );
    let error = acacia_scripting_core::error_buffer::peek_last_error();
    assert!(error.contains("cannot clone dead source entity"));
}
