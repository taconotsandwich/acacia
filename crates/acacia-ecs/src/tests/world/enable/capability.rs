use super::*;
use crate::{Active, IncludeInactive};
use alloc::boxed::Box;

#[derive(Clone, Debug, PartialEq)]
struct Data(u32);
crate::impl_component!(Data);

#[test]
fn ordinary_components_reject_both_toggle_values_and_preserve_every_instance() {
    let mut world = World::new();
    let id = world.register_component::<Data>("Data");
    let entity = world.spawn();
    world.add_instance(entity, Data(7));
    world.add_instance(entity, Data(9));
    let cursor = world.change_cursor();
    for index in 0..3 {
        for enabled in [false, true] {
            assert!(!world.set_instance_enabled_by_id(entity, id, index, enabled));
        }
    }
    assert_eq!(world.change_cursor(), cursor);
    assert_eq!(world.get_component::<Data>(entity).as_deref(), Some(&Data(7)));
    let mut values = Vec::new();
    world.for_each_instance::<Data>(Active, |_, value| values.push(value.0));
    assert_eq!(values, [7, 9]);
    world.set_active(entity, false);
    let mut active = 0;
    world.query_each::<&Data, Active, ()>(|_| active += 1);
    assert_eq!(active, 0);
    world.query_each::<&Data, IncludeInactive, ()>(|(activity, data)| {
        assert!(!activity.is_active());
        assert_eq!(data.0, 7);
    });
    assert_eq!(world.get_component::<Data>(entity).as_deref(), Some(&Data(7)));
    assert!(!world.snapshot().component_is_enableable(id));
}

#[test]
fn a_dynamic_registration_cannot_grant_enableability_to_a_rust_type() {
    let mut world = World::new();
    let id = world.register_component::<Data>("Data");
    let rejected = std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| {
        world.component_registry_mut().register_dynamic_enablement(id);
    }));
    assert!(rejected.is_err());
    assert!(!world.component_is_enableable(id));
}

#[test]
fn dynamic_scripts_opt_in_and_keep_the_capability_in_snapshots() {
    let mut world = World::new();
    let id = ComponentTypeId::next_dynamic();
    world.component_registry_mut().register_typed_by_id::<()>(id, "Script");
    world.component_registry_mut().register_dynamic_enablement(id);
    let entity = world.spawn();
    world.add_boxed_component_by_id(entity, id, Box::new(())).unwrap();
    assert!(world.set_instance_enabled_by_id(entity, id, 0, false));
    let snapshot = world.snapshot();
    assert!(snapshot.component_is_enableable(id));
    assert!(!snapshot.is_instance_enabled_by_id(entity, id, 0));
}

#[derive(Clone, Debug, PartialEq, crate::Component)]
#[component(enableable)]
struct Switch(u32);

#[test]
fn a_declared_type_gets_its_enable_track_through_each_typed_registration() {
    let mut world = World::new();
    let id = world.register_component::<Switch>("Switch");
    assert!(world.component_is_enableable(id));
    let entity = world.spawn();
    world.add_component(entity, Switch(1));
    assert!(world.set_instance_enabled_by_id(entity, id, 0, false));
    assert!(!world.is_component_enabled::<Switch>(entity));

    let mut world = World::new();
    let id = world.component_registry_mut().register::<Switch>("Switch");
    assert!(world.component_is_enableable(id));
}

#[test]
fn inserting_a_declared_type_registers_its_enable_track() {
    let mut world = World::new();
    let entity = world.spawn();
    world.insert(entity, Switch(1));
    assert!(world.component_is_enableable(ComponentTypeId::of::<Switch>()));
    assert!(world.set_component_enabled::<Switch>(entity, false));
    assert!(!world.is_component_enabled::<Switch>(entity));
}

#[test]
fn a_plain_type_refuses_instance_enable_writes_however_it_is_registered() {
    let mut world = World::new();
    let entity = world.spawn();
    world.insert(entity, Data(3));
    let id = ComponentTypeId::of::<Data>();
    assert!(!world.component_is_enableable(id));
    assert!(!world.set_instance_enabled_by_id(entity, id, 0, false));
    assert_eq!(world.get::<Data>(entity).as_deref(), Some(&Data(3)));

    let mut world = World::new();
    let id = world.register_component::<Data>("Data");
    let entity = world.spawn();
    world.add_component(entity, Data(3));
    assert!(!world.set_instance_enabled_by_id(entity, id, 0, false));
}

#[test]
fn an_ordinary_component_reads_as_not_enabled_at_every_instance() {
    let mut world = World::new();
    let id = world.register_component::<Data>("Data");
    let entity = world.spawn();
    world.add_instance(entity, Data(7));
    world.add_instance(entity, Data(9));
    for index in 0..3 {
        assert!(!world.is_instance_enabled_by_id(entity, id, index));
    }
    assert!(!world.snapshot().is_instance_enabled_by_id(entity, id, 0));
}

#[test]
fn a_dynamic_script_added_before_it_opts_in_reads_enabled_once_it_does() {
    let mut world = World::new();
    let id = ComponentTypeId::next_dynamic();
    world.component_registry_mut().register_typed_by_id::<()>(id, "Script");
    let entity = world.spawn();
    world.add_boxed_component_by_id(entity, id, Box::new(())).unwrap();
    assert!(!world.is_instance_enabled_by_id(entity, id, 0));

    world.component_registry_mut().register_dynamic_enablement(id);
    assert!(world.is_instance_enabled_by_id(entity, id, 0));
    assert!(world.snapshot().is_instance_enabled_by_id(entity, id, 0));

    assert!(world.set_instance_enabled_by_id(entity, id, 0, false));
    assert!(!world.is_instance_enabled_by_id(entity, id, 0));
}

#[test]
fn an_enableable_component_reads_by_the_table_the_entity_is_in() {
    let mut world = World::new();
    let id = world.register_component::<Switch>("Switch");
    world.register_component::<Data>("Data");
    let with = world.spawn();
    world.add_component(with, Switch(1));
    let without = world.spawn();
    world.add_component(without, Data(1));
    let empty = world.spawn();

    assert!(world.is_instance_enabled_by_id(with, id, 0));
    assert!(!world.is_instance_enabled_by_id(with, id, 1));
    assert!(!world.is_instance_enabled_by_id(without, id, 0));
    assert!(!world.is_instance_enabled_by_id(empty, id, 0));

    world.add_component(without, Switch(2));
    assert!(world.is_instance_enabled_by_id(without, id, 0));
    world.despawn(with);
    assert!(!world.is_instance_enabled_by_id(with, id, 0));
}
