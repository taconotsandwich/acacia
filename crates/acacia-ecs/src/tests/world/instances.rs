use super::*;
use crate::query::policy::IncludeInactive;

#[derive(Debug, Clone, Copy, PartialEq, crate::Component)]
pub(super) struct Collider {
    pub(super) radius: f32,
}

pub(super) fn world_with_collider() -> World {
    let mut world = World::new();
    world.register_component::<Collider>("Collider");
    world
}

#[test]
fn add_instance_first_uses_base() {
    let mut world = world_with_collider();
    let e = world.spawn();
    let idx = world.add_instance(e, Collider { radius: 1.0 });
    assert_eq!(idx, 0);
    // Should be accessible via normal get_component.
    assert_eq!(
        world.get_component::<Collider>(e).as_deref(),
        Some(&Collider { radius: 1.0 })
    );
}

#[test]
fn add_multiple_instances() {
    let mut world = world_with_collider();
    let e = world.spawn();
    let i0 = world.add_instance(e, Collider { radius: 1.0 });
    let i1 = world.add_instance(e, Collider { radius: 2.0 });
    let i2 = world.add_instance(e, Collider { radius: 3.0 });
    assert_eq!(i0, 0);
    assert_eq!(i1, 1);
    assert_eq!(i2, 2);

    let mut instances = Vec::new();
    world.for_each_instance_of::<Collider>(e, |collider| instances.push(*collider));
    assert_eq!(instances.len(), 3);
    assert_eq!(instances[0], Collider { radius: 1.0 });
    assert_eq!(instances[1], Collider { radius: 2.0 });
    assert_eq!(instances[2], Collider { radius: 3.0 });
}

#[test]
fn for_each_instance_of_single_visits_one() {
    let mut world = world_with_collider();
    let e = world.spawn();
    world.add_component(e, Collider { radius: 5.0 });

    let mut instances = Vec::new();
    world.for_each_instance_of::<Collider>(e, |collider| instances.push(*collider));
    assert_eq!(instances.len(), 1);
    assert_eq!(instances[0], Collider { radius: 5.0 });
}

#[test]
fn for_each_instance_of_none_visits_nothing() {
    let mut world = world_with_collider();
    let e = world.spawn();
    let mut visits = 0;
    world.for_each_instance_of::<Collider>(e, |_| visits += 1);
    assert_eq!(visits, 0);
}

#[test]
fn statically_registered_components_reject_byte_reads() {
    let mut world = world_with_collider();
    let e = world.spawn();
    world.add_component(e, Collider { radius: 5.0 });

    let type_id = ComponentTypeId::of::<Collider>();
    assert!(world.get_component_bytes_by_id(e, type_id).is_none());
    let error = match world.get_instance_by_id(e, type_id, 0) {
        Ok(_) => panic!("typed component byte read must fail"),
        Err(error) => error,
    };
    assert_eq!(error, InstanceLookupError::NotByteAccessible { name: "Collider" });
    assert_eq!(error.to_string(), "component 'Collider' is not byte-accessible");
}

#[test]
fn get_instance_by_id_reports_structured_errors() {
    let mut world = World::new();
    let unregistered = ComponentTypeId::next_dynamic();
    let id = ComponentTypeId::next_dynamic();
    world
        .component_registry_mut()
        .register_by_id(id, core::alloc::Layout::new::<u32>(), None, None, "Charge");
    let entity = world.spawn();

    assert!(matches!(
        world.get_instance_by_id(entity, unregistered, 0),
        Err(InstanceLookupError::NotRegistered)
    ));
    assert!(matches!(
        world.get_instance_by_id(entity, id, 0),
        Err(InstanceLookupError::NotFound)
    ));

    world.add_instance_by_id(entity, id, &10u32.to_ne_bytes()).unwrap();
    assert!(matches!(
        world.get_instance_by_id(entity, id, 1),
        Err(InstanceLookupError::IndexOutOfRange)
    ));

    world.despawn(entity);
    assert!(matches!(
        world.get_instance_by_id(entity, id, 0),
        Err(InstanceLookupError::EntityDead)
    ));
}

#[test]
fn add_instance_by_id_rejects_a_typed_id() {
    let mut world = world_with_collider();
    let entity = world.spawn();
    assert_eq!(
        world.add_instance_by_id(entity, ComponentTypeId::of::<Collider>(), &5.0f32.to_ne_bytes(),),
        Err(DynamicComponentError::NotByteAccessible)
    );
    assert!(world.get_component::<Collider>(entity).is_none());
}

#[test]
fn add_instance_by_id_returns_the_index_that_reads_the_added_instance() {
    let mut world = World::new();
    let id = ComponentTypeId::next_dynamic();
    world
        .component_registry_mut()
        .register_by_id(id, core::alloc::Layout::new::<u32>(), None, None, "Charge");
    let entity = world.spawn();

    for value in [10u32, 20, 30] {
        let index = world
            .add_instance_by_id(entity, id, &value.to_ne_bytes())
            .expect("byte-accessible instance");
        let bytes = world.get_instance_by_id(entity, id, index).expect("added instance");
        assert_eq!(u32::from_ne_bytes(bytes[..4].try_into().expect("u32 row")), value);
    }
    assert_eq!(world.get_instance_count_by_id(entity, id), 3);
}

#[test]
fn remove_extra_instance() {
    let mut world = world_with_collider();
    let e = world.spawn();
    world.add_instance(e, Collider { radius: 1.0 });
    world.add_instance(e, Collider { radius: 2.0 });
    world.add_instance(e, Collider { radius: 3.0 });

    // Remove extra_index 0 (the 2nd overall instance, radius 2.0).
    // Side-table uses swap-remove: radius 3.0 moves to index 0.
    assert!(world.remove_instance::<Collider>(e, 0));

    let mut instances = Vec::new();
    world.for_each_instance_of::<Collider>(e, |collider| instances.push(*collider));
    assert_eq!(instances.len(), 2);
    assert_eq!(instances[0], Collider { radius: 1.0 }); // base unchanged
    assert_eq!(instances[1], Collider { radius: 3.0 }); // swapped from end
}

#[test]
fn remove_instance_out_of_range() {
    let mut world = world_with_collider();
    let e = world.spawn();
    world.add_instance(e, Collider { radius: 1.0 });
    assert!(!world.remove_instance::<Collider>(e, 0)); // no extras
    assert!(!world.remove_instance::<Collider>(e, 5)); // out of range
}

#[test]
fn despawn_cleans_multi_instances() {
    let mut world = world_with_collider();
    let e = world.spawn();
    world.add_instance(e, Collider { radius: 1.0 });
    world.add_instance(e, Collider { radius: 2.0 });

    world.despawn(e);

    let base_id = ComponentTypeId::of::<Collider>();
    assert_eq!(world.multi_instance_map().extra_count(e, base_id), 0);
}

#[test]
fn for_each_instance_across_entities() {
    let mut world = world_with_collider();
    let e1 = world.spawn();
    let e2 = world.spawn();

    world.add_instance(e1, Collider { radius: 1.0 });
    world.add_instance(e1, Collider { radius: 2.0 });
    world.add_instance(e2, Collider { radius: 3.0 });

    let mut all = Vec::new();
    world.for_each_instance::<Collider>(IncludeInactive, |entity, collider| {
        all.push((entity, collider.radius));
    });
    assert_eq!(all.len(), 3);

    // Check that all values are present (order may vary).
    let radii: Vec<f32> = all.iter().map(|(_, radius)| *radius).collect();
    assert!(radii.contains(&1.0));
    assert!(radii.contains(&2.0));
    assert!(radii.contains(&3.0));
}

#[test]
fn multi_instance_on_add_hooks_fire() {
    use alloc::sync::Arc;
    use core::sync::atomic::{AtomicU32, Ordering};

    let mut world = world_with_collider();
    let counter = Arc::new(AtomicU32::new(0));
    let c = counter.clone();
    world.on_add(
        ComponentTypeId::of::<Collider>(),
        ComponentHook {
            label: "count_colliders",
            callback: Arc::new(move |_world, _entity| {
                c.fetch_add(1, Ordering::Relaxed);
            }),
        },
    );

    let e = world.spawn();
    world.add_instance(e, Collider { radius: 1.0 }); // fires hook (base add)
    world.add_instance(e, Collider { radius: 2.0 }); // fires hook (extra -> base type)

    assert_eq!(counter.load(Ordering::Relaxed), 2);
}

#[test]
fn multi_instance_on_remove_hooks_fire_on_despawn() {
    use alloc::sync::Arc;
    use core::sync::atomic::{AtomicU32, Ordering};

    let mut world = world_with_collider();
    let counter = Arc::new(AtomicU32::new(0));
    let c = counter.clone();
    world.on_remove(
        ComponentTypeId::of::<Collider>(),
        ComponentHook {
            label: "count_removes",
            callback: Arc::new(move |_world, _entity| {
                c.fetch_add(1, Ordering::Relaxed);
            }),
        },
    );

    let e = world.spawn();
    world.add_instance(e, Collider { radius: 1.0 });
    world.add_instance(e, Collider { radius: 2.0 });

    world.despawn(e);

    // Should fire: once for extras, once for base archetype removal.
    assert_eq!(counter.load(Ordering::Relaxed), 2);
}

#[test]
fn remove_base_component_cleans_extras() {
    let mut world = world_with_collider();
    let e = world.spawn();
    world.add_instance(e, Collider { radius: 1.0 });
    world.add_instance(e, Collider { radius: 2.0 });
    world.add_instance(e, Collider { radius: 3.0 });

    // Removing the base should also remove all extras.
    world.remove_component::<Collider>(e);

    assert!(world.get_component::<Collider>(e).is_none());
    let base_id = ComponentTypeId::of::<Collider>();
    assert_eq!(world.multi_instance_map().extra_count(e, base_id), 0);
}

#[test]
fn no_archetype_change_for_extras() {
    let mut world = world_with_collider();
    world.register_component::<Position>("Position");
    let e = world.spawn();
    world.add_component(e, Position { x: 0.0, y: 0.0, z: 0.0 });
    world.add_instance(e, Collider { radius: 1.0 });

    let meta_before = world.entity_meta(e);

    // Adding extras should NOT change the archetype.
    world.add_instance(e, Collider { radius: 2.0 });
    world.add_instance(e, Collider { radius: 3.0 });

    let meta_after = world.entity_meta(e);
    assert_eq!(meta_before.archetype_id, meta_after.archetype_id);
}

#[test]
fn multi_instance_on_remove_hooks_fire_on_remove_instance() {
    use alloc::sync::Arc;
    use core::sync::atomic::{AtomicU32, Ordering};

    let mut world = world_with_collider();
    let counter = Arc::new(AtomicU32::new(0));
    let c = counter.clone();
    world.on_remove(
        ComponentTypeId::of::<Collider>(),
        ComponentHook {
            label: "count_removes",
            callback: Arc::new(move |_world, _entity| {
                c.fetch_add(1, Ordering::Relaxed);
            }),
        },
    );

    let e = world.spawn();
    world.add_instance(e, Collider { radius: 1.0 });
    world.add_instance(e, Collider { radius: 2.0 });

    world.remove_instance::<Collider>(e, 0);

    assert_eq!(counter.load(Ordering::Relaxed), 1);
}

// ---------------------------------------------------------------------------
// Structural epoch
//
// The epoch is a validity token for raw component pointers handed across the
// FFI boundary. The contract these tests pin down: it bumps on every op that
// can relocate component storage (spawn, flush, despawn, add/remove-driven
// archetype migration, clone) and stays put on pure value writes and reads.
// Conservative over-bumping is acceptable; a missed bump would be a UAF.
// ---------------------------------------------------------------------------
