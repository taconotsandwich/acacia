use super::instances::{world_with_collider, Collider};
use super::*;

#[test]
fn structural_epoch_starts_at_zero() {
    let world = World::new();
    assert_eq!(world.structural_epoch(), 0);
}

#[test]
fn spawn_bumps_structural_epoch() {
    let mut world = World::new();
    let before = world.structural_epoch();
    world.spawn();
    assert!(
        world.structural_epoch() > before,
        "spawn must advance the structural epoch"
    );
    let mid = world.structural_epoch();
    world.spawn();
    assert!(
        world.structural_epoch() > mid,
        "each spawn advances the epoch again"
    );
}

#[test]
fn despawn_bumps_structural_epoch() {
    let mut world = World::new();
    let e = world.spawn();
    let before = world.structural_epoch();
    assert!(world.despawn(e));
    assert!(
        world.structural_epoch() > before,
        "despawn must advance the structural epoch"
    );
}

#[test]
fn despawn_of_dead_entity_does_not_bump() {
    let mut world = World::new();
    let e = world.spawn();
    world.despawn(e);
    let before = world.structural_epoch();
    // Second despawn is a no-op: the entity is already dead, no storage moves.
    assert!(!world.despawn(e));
    assert_eq!(
        world.structural_epoch(),
        before,
        "a no-op despawn must not move the epoch"
    );
}

#[test]
fn add_component_structural_move_bumps_epoch() {
    let mut world = world_with_components();
    let e = world.spawn();
    let before = world.structural_epoch();
    world.add_component(e, Health { hp: 100 });
    assert!(
        world.structural_epoch() > before,
        "gaining a component migrates archetypes and must bump"
    );
}

#[test]
fn add_component_inplace_overwrite_does_not_bump() {
    let mut world = world_with_components();
    let e = world.spawn();
    world.add_component(e, Health { hp: 100 });
    // Now the entity already has Health; re-adding overwrites in place with no
    // archetype migration, so no pointer can be invalidated.
    let before = world.structural_epoch();
    world.add_component(e, Health { hp: 7 });
    assert_eq!(
        world.structural_epoch(),
        before,
        "in-place component overwrite is a value write, not a structural change"
    );
    assert_eq!(world.get_component::<Health>(e), Some(&Health { hp: 7 }));
}

#[test]
fn remove_component_bumps_epoch() {
    let mut world = world_with_components();
    let e = world.spawn();
    world.add_component(e, Health { hp: 100 });
    let before = world.structural_epoch();
    assert!(world.remove_component::<Health>(e));
    assert!(
        world.structural_epoch() > before,
        "losing a component migrates archetypes and must bump"
    );
}

#[test]
fn component_value_write_does_not_bump() {
    let mut world = world_with_components();
    let e = world.spawn();
    world.add_component(e, Health { hp: 100 });
    let before = world.structural_epoch();
    if let Some(h) = world.get_component_mut::<Health>(e) {
        h.hp = 50;
    }
    assert_eq!(
        world.structural_epoch(),
        before,
        "mutating a component's bytes in place must not move the epoch"
    );
    assert_eq!(world.get_component::<Health>(e), Some(&Health { hp: 50 }));
}

#[test]
fn reads_do_not_bump_epoch() {
    let mut world = world_with_components();
    let e = world.spawn();
    world.add_component(e, Health { hp: 100 });
    let before = world.structural_epoch();
    let _ = world.get_component::<Health>(e);
    let _ = world.is_alive(e);
    let _ = world.all_entities().count();
    assert_eq!(
        world.structural_epoch(),
        before,
        "pure reads must never move the epoch"
    );
}

#[test]
fn reserve_entity_does_not_bump_but_flush_does() {
    let mut world = world_with_components();
    let before = world.structural_epoch();
    let e = world.reserve_entity();
    assert_eq!(
        world.structural_epoch(),
        before,
        "reserving only touches the entity allocator, not archetype columns"
    );
    world.flush_reserved_entity(e);
    assert!(
        world.structural_epoch() > before,
        "flushing inserts the reserved entity into a column and must bump"
    );
}

#[test]
fn flush_reserved_entity_second_call_does_not_bump() {
    let mut world = world_with_components();
    let e = world.reserve_entity();
    world.flush_reserved_entity(e);
    let before = world.structural_epoch();
    // Already flushed: no column mutation on the repeat call.
    world.flush_reserved_entity(e);
    assert_eq!(
        world.structural_epoch(),
        before,
        "a redundant flush is a no-op and must not bump"
    );
}

#[test]
fn clone_single_entity_bumps_epoch() {
    let mut world = world_with_components();
    let source = world.spawn();
    world.add_component(
        source,
        Position {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
    );
    let before = world.structural_epoch();
    let component_type_ids = world.cloned_component_type_ids(source);
    let _cloned = world.clone_single_entity(source, &component_type_ids);
    assert!(
        world.structural_epoch() > before,
        "cloning spawns a new entity and populates its columns, so it must bump"
    );
}

#[test]
fn first_add_instance_bumps_but_side_table_extra_does_not() {
    let mut world = world_with_collider();
    let e = world.spawn();

    // First instance routes through the normal add_component path (archetype
    // column), which relocates storage and must bump.
    let before_first = world.structural_epoch();
    world.add_instance(e, Collider { radius: 1.0 });
    assert!(
        world.structural_epoch() > before_first,
        "the first instance lands in an archetype column and must bump"
    );

    // Subsequent instances live in the multi-instance side table, which never
    // touches archetype columns, so no archetype-backed pointer is invalidated.
    let before_extra = world.structural_epoch();
    world.add_instance(e, Collider { radius: 2.0 });
    assert_eq!(
        world.structural_epoch(),
        before_extra,
        "extra instances go to the side table and must not bump the archetype epoch"
    );
}

#[test]
fn raw_component_pointer_is_stable_while_epoch_unchanged() {
    use std::alloc::Layout;

    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    struct FieldBlob {
        a: u64,
        b: u32,
        flag: u8,
        _pad: [u8; 3],
    }

    let mut world = World::new();
    let comp_id = ComponentTypeId::next_dynamic();
    // SAFETY: `FieldBlob` is Send + Sync and the registration uses its exact
    // layout with no custom glue.
    unsafe {
        world.component_registry_mut().register_by_id(
            comp_id,
            Layout::new::<FieldBlob>(),
            None,
            None,
            "FieldBlob",
        );
    }

    let e = world.spawn();
    let blob = FieldBlob {
        a: 42,
        b: 7,
        flag: 1,
        _pad: [0; 3],
    };
    unsafe {
        world
            .add_component_by_id(
                e,
                comp_id,
                &blob as *const FieldBlob as *const u8,
                std::mem::size_of::<FieldBlob>(),
            )
            .unwrap();
    }

    // Fetch the raw pointer and record the epoch it was valid against.
    let epoch_at_fetch = world.structural_epoch();
    let ptr = unsafe { world.get_component_ptr_mut_by_id(e, comp_id) }.expect("blob present");

    // The pointer must genuinely address the field bytes.
    unsafe {
        let view = &*(ptr as *const FieldBlob);
        assert_eq!(view.a, 42);
        assert_eq!(view.b, 7);
        assert_eq!(view.flag, 1);
    }

    // A value write through the pointer is not a structural op: the epoch holds
    // and the same pointer keeps addressing the same bytes.
    unsafe {
        (*(ptr as *mut FieldBlob)).a = 99;
    }
    assert_eq!(
        world.structural_epoch(),
        epoch_at_fetch,
        "writing through the pointer must not move the epoch"
    );
    let ptr_again =
        unsafe { world.get_component_ptr_mut_by_id(e, comp_id) }.expect("blob still present");
    assert_eq!(
        ptr, ptr_again,
        "with the epoch unchanged the storage has not moved, so the pointer is stable"
    );
    unsafe {
        assert_eq!((*(ptr_again as *const FieldBlob)).a, 99);
    }

    // A structural op (spawning another entity) advances the epoch, signalling
    // any holder that a cached pointer must be re-fetched before use.
    world.spawn();
    assert!(
        world.structural_epoch() > epoch_at_fetch,
        "a structural op after the fetch must advance the epoch so holders re-fetch"
    );
}
