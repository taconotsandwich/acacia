use alloc::sync::Arc;
use alloc::vec::Vec;
use core::panic::AssertUnwindSafe;
use core::sync::atomic::{AtomicUsize, Ordering};
use std::panic::catch_unwind;

use acacia_core::ComponentTypeId;

use super::World;
use crate::query::policy::IncludeInactive;

#[derive(crate::Component)]
struct ColumnA {
    value: u32,
    drops: Arc<AtomicUsize>,
    panic_on_drop: bool,
}

#[derive(crate::Component)]
struct ColumnB {
    value: u32,
    drops: Arc<AtomicUsize>,
    panic_on_drop: bool,
}

impl ColumnA {
    fn new(value: u32, drops: &Arc<AtomicUsize>) -> Self {
        Self {
            value,
            drops: Arc::clone(drops),
            panic_on_drop: false,
        }
    }

    fn panicking(value: u32, drops: &Arc<AtomicUsize>) -> Self {
        Self {
            value,
            drops: Arc::clone(drops),
            panic_on_drop: true,
        }
    }
}

impl ColumnB {
    fn new(value: u32, drops: &Arc<AtomicUsize>) -> Self {
        Self {
            value,
            drops: Arc::clone(drops),
            panic_on_drop: false,
        }
    }
}

impl Drop for ColumnA {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::SeqCst);
        if self.panic_on_drop {
            panic!("intentional ColumnA drop panic");
        }
    }
}

impl Drop for ColumnB {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::SeqCst);
        if self.panic_on_drop {
            panic!("intentional ColumnB drop panic");
        }
    }
}

fn world_with_columns() -> World {
    let mut world = World::new();
    world.register_component::<ColumnA>("ColumnA");
    world.register_component::<ColumnB>("ColumnB");
    world
}

fn assert_active_matches_nonempty(world: &World) {
    let expected: Vec<_> = world
        .archetypes()
        .tables()
        .filter(|table| !table.is_empty())
        .map(|table| table.id())
        .collect();
    assert_eq!(world.archetypes().active_ids(), expected);
}

#[test]
fn despawn_drop_panic_completes_all_columns_and_swapped_metadata() {
    let mut world = world_with_columns();
    let removed_a_drops = Arc::new(AtomicUsize::new(0));
    let removed_b_drops = Arc::new(AtomicUsize::new(0));
    let swapped_a_drops = Arc::new(AtomicUsize::new(0));
    let swapped_b_drops = Arc::new(AtomicUsize::new(0));
    let removed = world.spawn();
    world.add_component(removed, ColumnA::panicking(11, &removed_a_drops));
    world.add_component(removed, ColumnB::new(12, &removed_b_drops));
    let swapped = world.spawn();
    world.add_component(swapped, ColumnA::new(21, &swapped_a_drops));
    world.add_component(swapped, ColumnB::new(22, &swapped_b_drops));

    let result = catch_unwind(AssertUnwindSafe(|| {
        world.despawn(removed);
    }));

    assert!(result.is_err());
    assert!(!world.is_alive(removed));
    assert!(world.is_alive(swapped));
    assert_eq!(world.alive_count(), 1);
    assert_eq!(removed_a_drops.load(Ordering::SeqCst), 1);
    assert_eq!(removed_b_drops.load(Ordering::SeqCst), 1);
    assert_eq!(swapped_a_drops.load(Ordering::SeqCst), 0);
    assert_eq!(swapped_b_drops.load(Ordering::SeqCst), 0);
    assert_active_matches_nonempty(&world);
    assert_eq!(
        world.get_component::<ColumnA>(swapped).expect("A").value,
        21
    );
    assert_eq!(
        world.get_component::<ColumnB>(swapped).expect("B").value,
        22
    );
    assert!(!world.despawn_in_progress.contains(&removed));

    let recycled = world.spawn();
    assert_eq!(recycled.index(), removed.index());
    assert!(world.is_alive(recycled));
    drop(world);
    assert_eq!(swapped_a_drops.load(Ordering::SeqCst), 1);
    assert_eq!(swapped_b_drops.load(Ordering::SeqCst), 1);
}

#[test]
fn despawn_extra_drop_panic_cleans_every_multi_instance_type() {
    let mut world = world_with_columns();
    let base_a_drops = Arc::new(AtomicUsize::new(0));
    let extra_a_drops = Arc::new(AtomicUsize::new(0));
    let later_extra_a_drops = Arc::new(AtomicUsize::new(0));
    let base_b_drops = Arc::new(AtomicUsize::new(0));
    let extra_b_drops = Arc::new(AtomicUsize::new(0));
    let entity = world.spawn();
    world.add_instance(entity, ColumnA::new(1, &base_a_drops));
    world.add_instance(entity, ColumnA::panicking(2, &extra_a_drops));
    world.add_instance(entity, ColumnA::new(5, &later_extra_a_drops));
    world.add_instance(entity, ColumnB::new(3, &base_b_drops));
    world.add_instance(entity, ColumnB::new(4, &extra_b_drops));

    let result = catch_unwind(AssertUnwindSafe(|| {
        world.despawn(entity);
    }));

    assert!(result.is_err());
    assert!(!world.is_alive(entity));
    assert_eq!(world.alive_count(), 0);
    assert_eq!(base_a_drops.load(Ordering::SeqCst), 1);
    assert_eq!(extra_a_drops.load(Ordering::SeqCst), 1);
    assert_eq!(later_extra_a_drops.load(Ordering::SeqCst), 1);
    assert_eq!(base_b_drops.load(Ordering::SeqCst), 1);
    assert_eq!(extra_b_drops.load(Ordering::SeqCst), 1);
    assert_active_matches_nonempty(&world);
    assert!(
        world
            .multi_instance_map()
            .entity_base_types(entity)
            .is_empty()
    );
    assert_eq!(
        world
            .multi_instance_map()
            .extra_count(entity, ComponentTypeId::of::<ColumnA>()),
        0
    );
    assert_eq!(
        world
            .multi_instance_map()
            .extra_count(entity, ComponentTypeId::of::<ColumnB>()),
        0
    );
    let mut column_a_count = 0;
    world.for_each_instance::<ColumnA>(IncludeInactive, |_, _| column_a_count += 1);
    assert_eq!(column_a_count, 0);
    let mut column_b_count = 0;
    world.for_each_instance::<ColumnB>(IncludeInactive, |_, _| column_b_count += 1);
    assert_eq!(column_b_count, 0);
    assert!(!world.despawn_in_progress.contains(&entity));

    let replacement = world.spawn();
    assert!(world.is_alive(replacement));
}
