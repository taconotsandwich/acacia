use super::*;
use crate::{Active, IncludeInactive};

#[derive(Clone, Debug, PartialEq)]
struct Data(u32);
crate::impl_component!(Data);

#[test]
fn ordinary_components_reject_both_toggle_values_and_preserve_every_instance() {
    let mut world = World::new();
    let id = world.register_clonable_component::<Data>("Data");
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
    assert_eq!(
        world.get_component::<Data>(entity).as_deref(),
        Some(&Data(7))
    );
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
    assert_eq!(
        world.get_component::<Data>(entity).as_deref(),
        Some(&Data(7))
    );
    assert!(!world.snapshot().component_is_enableable(id));
}

#[test]
fn a_dynamic_registration_cannot_grant_enableability_to_a_rust_type() {
    let mut world = World::new();
    let id = world.register_component::<Data>("Data");
    let rejected = std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| {
        world
            .component_registry_mut()
            .register_dynamic_enablement(id);
    }));
    assert!(rejected.is_err());
    assert!(!world.component_is_enableable(id));
}

#[test]
fn dynamic_scripts_opt_in_and_keep_the_capability_in_snapshots() {
    let mut world = World::new();
    let id = ComponentTypeId::next_dynamic();
    world
        .component_registry_mut()
        .register_typed_by_id::<()>(id, "Script");
    world
        .component_registry_mut()
        .register_dynamic_enablement(id);
    let entity = world.spawn();
    world
        .add_boxed_component_by_id(entity, id, Box::new(()))
        .unwrap();
    assert!(world.set_instance_enabled_by_id(entity, id, 0, false));
    let snapshot = world.snapshot();
    assert!(snapshot.component_is_enableable(id));
    assert!(!snapshot.is_instance_enabled_by_id(entity, id, 0));
}
