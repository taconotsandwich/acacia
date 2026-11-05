use alloc::sync::Arc;
use alloc::vec::Vec;
use core::alloc::Layout;
use core::panic::AssertUnwindSafe;
use core::sync::atomic::{AtomicUsize, Ordering};
use std::panic::catch_unwind;
use std::sync::Mutex;

use acacia_core::{ComponentTypeId, DropFn, RemovalPolicy};

use super::{ComponentHook, World};
use crate::query::policy::IncludeInactive;

#[derive(crate::Component)]
struct TrackedValue {
    value: u32,
    drops: Arc<AtomicUsize>,
    panic_on_drop: bool,
}

#[derive(crate::Component)]
struct ReplacementMarker;

#[derive(crate::Component)]
struct TrackedA(Arc<AtomicUsize>);

#[derive(crate::Component)]
struct TrackedB(Arc<AtomicUsize>);

#[derive(Default, crate::Component)]
struct TypedRequired;

#[derive(Default, crate::Component)]
struct TypedDependent;

impl Drop for TrackedA {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

impl Drop for TrackedB {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

impl TrackedValue {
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

impl Drop for TrackedValue {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::SeqCst);
        if self.panic_on_drop {
            panic!("intentional tracked-value drop panic");
        }
    }
}

fn world_with_tracked_value() -> World {
    let mut world = World::new();
    world.register_component::<TrackedValue>("TrackedValue");
    world
}

#[test]
fn dynamic_scalar_removal_cleans_extras_with_typed_hook_observations() {
    let mut world = world_with_tracked_value();
    let type_id = ComponentTypeId::of::<TrackedValue>();
    let drops = Arc::new(AtomicUsize::new(0));
    let observations = Arc::new(Mutex::new(Vec::new()));
    let hook_observations = Arc::clone(&observations);
    world.on_remove(
        type_id,
        ComponentHook {
            label: "observe_dynamic_multi_removal",
            callback: Arc::new(move |world, entity| {
                hook_observations.lock().expect("observation lock").push((
                    world.has_component_by_id(entity, type_id),
                    world.multi_instance_map().extra_count(entity, type_id),
                ));
            }),
        },
    );
    let entity = world.spawn();
    world.add_instance(entity, TrackedValue::new(1, &drops));
    world.add_instance(entity, TrackedValue::new(2, &drops));

    assert_eq!(world.remove_component_by_id(entity, type_id), Ok(true));

    assert_eq!(drops.load(Ordering::SeqCst), 2);
    assert_eq!(
        *observations.lock().expect("observation lock"),
        [(false, 1), (false, 0)]
    );
    let mut count = 0;
    world.for_each_instance::<TrackedValue>(IncludeInactive, |_, _| count += 1);
    assert_eq!(count, 0);
}

#[test]
fn base_drop_panic_cannot_orphan_multi_instance_extras() {
    let mut world = world_with_tracked_value();
    let type_id = ComponentTypeId::of::<TrackedValue>();
    let base_drops = Arc::new(AtomicUsize::new(0));
    let extra_drops = Arc::new(AtomicUsize::new(0));
    let replacement_drops = Arc::new(AtomicUsize::new(0));
    let entity = world.spawn();
    world.add_instance(entity, TrackedValue::panicking(1, &base_drops));
    world.add_instance(entity, TrackedValue::new(2, &extra_drops));

    let result = catch_unwind(AssertUnwindSafe(|| {
        let _ = world.remove_component_by_id(entity, type_id);
    }));

    assert!(result.is_err());
    assert_eq!(base_drops.load(Ordering::SeqCst), 1);
    assert_eq!(extra_drops.load(Ordering::SeqCst), 1);
    assert!(world.is_alive(entity));
    assert_eq!(world.multi_instance_map().extra_count(entity, type_id), 0);
    let mut count = 0;
    world.for_each_instance::<TrackedValue>(IncludeInactive, |_, _| count += 1);
    assert_eq!(count, 0);

    world.add_component(entity, TrackedValue::new(3, &replacement_drops));
    let mut instance_count = 0;
    world.for_each_instance_of::<TrackedValue>(entity, |_| instance_count += 1);
    assert_eq!(instance_count, 1);
    assert!(world.remove_component::<TrackedValue>(entity));
    assert_eq!(replacement_drops.load(Ordering::SeqCst), 1);
}

#[test]
fn extra_hook_panic_cleans_storage_and_restores_hook_depth() {
    let mut world = world_with_tracked_value();
    let type_id = ComponentTypeId::of::<TrackedValue>();
    let drops = Arc::new(AtomicUsize::new(0));
    let hook_calls = Arc::new(AtomicUsize::new(0));
    let hook_calls_for_callback = Arc::clone(&hook_calls);
    world.on_remove(
        type_id,
        ComponentHook {
            label: "panic_once",
            callback: Arc::new(move |_world, _entity| {
                if hook_calls_for_callback.fetch_add(1, Ordering::SeqCst) == 0 {
                    panic!("intentional remove hook panic");
                }
            }),
        },
    );
    let entity = world.spawn();
    world.add_instance(entity, TrackedValue::new(1, &drops));
    world.add_instance(entity, TrackedValue::new(2, &drops));

    let result = catch_unwind(AssertUnwindSafe(|| {
        let _ = world.remove_component_by_id(entity, type_id);
    }));

    assert!(result.is_err());
    assert_eq!(world.hook_depth, 0);
    assert_eq!(drops.load(Ordering::SeqCst), 2);
    assert_eq!(world.multi_instance_map().extra_count(entity, type_id), 0);
    let mut count = 0;
    world.for_each_instance::<TrackedValue>(IncludeInactive, |_, _| count += 1);
    assert_eq!(count, 0);

    world.add_component(entity, TrackedValue::new(3, &drops));
    assert!(world.remove_component::<TrackedValue>(entity));
    assert_eq!(world.hook_depth, 0);
    assert_eq!(drops.load(Ordering::SeqCst), 3);
}

#[test]
fn overwrite_old_drop_panic_leaves_new_value_singly_owned() {
    let mut world = World::new();
    let type_id = ComponentTypeId::next_dynamic();
    let old_drops = Arc::new(AtomicUsize::new(0));
    let new_drops = Arc::new(AtomicUsize::new(0));
    let old_counter = Arc::clone(&old_drops);
    let new_counter = Arc::clone(&new_drops);
    let drop_fn = DropFn::new(Layout::new::<u32>(), move |bytes| {
        let value = u32::from_ne_bytes(bytes.try_into().expect("u32 row"));
        if value == 1 {
            old_counter.fetch_add(1, Ordering::SeqCst);
            panic!("intentional old drop panic");
        }
        new_counter.fetch_add(1, Ordering::SeqCst);
    });
    world.component_registry_mut().register_by_id(
        type_id,
        Layout::new::<u32>(),
        Some(drop_fn),
        None,
        "TrackedValue",
    );
    let entity = world.spawn();
    world
        .add_component_by_id(entity, type_id, &1u32.to_ne_bytes())
        .unwrap();

    let result = catch_unwind(AssertUnwindSafe(|| {
        let _ = world.add_component_by_id(entity, type_id, &2u32.to_ne_bytes());
    }));

    assert!(result.is_err());
    assert_eq!(old_drops.load(Ordering::SeqCst), 1);
    assert_eq!(new_drops.load(Ordering::SeqCst), 0);
    let stored = world.get_component_bytes_by_id(entity, type_id).unwrap();
    assert_eq!(u32::from_ne_bytes(stored[..4].try_into().unwrap()), 2);
    drop(stored);

    assert_eq!(world.remove_component_by_id(entity, type_id), Ok(true));
    assert_eq!(new_drops.load(Ordering::SeqCst), 1);
}

#[test]
fn typed_overwrite_old_drop_panic_leaves_new_value_singly_owned() {
    let mut world = world_with_tracked_value();
    let old_drops = Arc::new(AtomicUsize::new(0));
    let new_drops = Arc::new(AtomicUsize::new(0));
    let entity = world.spawn();
    world.add_component(entity, TrackedValue::panicking(1, &old_drops));

    let result = catch_unwind(AssertUnwindSafe(|| {
        world.add_component(entity, TrackedValue::new(2, &new_drops));
    }));

    assert!(result.is_err());
    assert_eq!(old_drops.load(Ordering::SeqCst), 1);
    assert_eq!(new_drops.load(Ordering::SeqCst), 0);
    assert_eq!(
        world
            .get_component::<TrackedValue>(entity)
            .expect("new value remains installed")
            .value,
        2
    );
    assert!(world.remove_component::<TrackedValue>(entity));
    assert_eq!(new_drops.load(Ordering::SeqCst), 1);
}

#[test]
fn reentrant_extra_drop_panic_cannot_leave_a_live_side_table_row() {
    let mut world = world_with_tracked_value();
    let type_id = ComponentTypeId::of::<TrackedValue>();
    let base_drops = Arc::new(AtomicUsize::new(0));
    let extra_drops = Arc::new(AtomicUsize::new(0));
    let entity = world.spawn();
    world.add_instance(entity, TrackedValue::new(1, &base_drops));
    world.add_instance(entity, TrackedValue::panicking(2, &extra_drops));
    world.on_remove(
        type_id,
        ComponentHook {
            label: "remove_panicking_extra",
            callback: Arc::new(move |world, entity| {
                world.remove_instance_by_id(entity, type_id, 0);
            }),
        },
    );

    let result = catch_unwind(AssertUnwindSafe(|| {
        let _ = world.remove_component_by_id(entity, type_id);
    }));

    assert!(result.is_err());
    assert_eq!(base_drops.load(Ordering::SeqCst), 1);
    assert_eq!(extra_drops.load(Ordering::SeqCst), 1);
    assert_eq!(world.hook_depth, 0);
    assert_eq!(world.multi_instance_map().extra_count(entity, type_id), 0);
    let mut count = 0;
    world.for_each_instance::<TrackedValue>(IncludeInactive, |_, _| count += 1);
    assert_eq!(count, 0);
}

#[test]
fn raw_extra_is_world_owned_when_add_hook_panics() {
    let mut world = World::new();
    let type_id = ComponentTypeId::next_dynamic();
    let drops = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&drops);
    let drop_fn = DropFn::new(Layout::new::<u32>(), move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
    });
    world.component_registry_mut().register_by_id(
        type_id,
        Layout::new::<u32>(),
        Some(drop_fn),
        None,
        "TrackedValue",
    );
    let entity = world.spawn();
    world
        .add_component_by_id(entity, type_id, &1u32.to_ne_bytes())
        .unwrap();
    world.on_add(
        type_id,
        ComponentHook {
            label: "panic_adding_extra",
            callback: Arc::new(|_world, _entity| {
                panic!("intentional add hook panic");
            }),
        },
    );
    let result = catch_unwind(AssertUnwindSafe(|| {
        let _ = world.add_instance_by_id(entity, type_id, &2u32.to_ne_bytes());
    }));

    assert!(result.is_err());
    assert_eq!(world.hook_depth, 0);
    assert_eq!(world.multi_instance_map().extra_count(entity, type_id), 1);
    assert_eq!(drops.load(Ordering::SeqCst), 0);
    assert_eq!(world.remove_component_by_id(entity, type_id), Ok(true));
    assert_eq!(drops.load(Ordering::SeqCst), 2);
}

#[test]
fn hook_can_replace_world_without_poisoning_depth() {
    let mut world = World::new();
    let type_id = world.register_component::<ReplacementMarker>("ReplacementMarker");
    let entity = world.spawn();
    world.add_component(entity, ReplacementMarker);
    world.on_remove(
        type_id,
        ComponentHook {
            label: "replace_world",
            callback: Arc::new(|world, _entity| {
                *world = World::new();
            }),
        },
    );

    assert_eq!(world.remove_component_by_id(entity, type_id), Ok(true));
    assert_eq!(world.hook_depth, 0);
    assert_eq!(world.alive_count(), 0);
    let replacement_entity = world.spawn();
    assert!(world.is_alive(replacement_entity));
}

#[test]
fn earlier_remove_hook_can_add_extras_for_a_later_removed_type() {
    let mut world = World::new();
    let type_a = world.register_component::<TrackedA>("TrackedA");
    let type_b = world.register_component::<TrackedB>("TrackedB");
    let drops_a = Arc::new(AtomicUsize::new(0));
    let drops_b = Arc::new(AtomicUsize::new(0));
    let entity = world.spawn();
    world.add_instance(entity, TrackedA(Arc::clone(&drops_a)));
    world.add_instance(entity, TrackedA(Arc::clone(&drops_a)));
    world.add_instance(entity, TrackedB(Arc::clone(&drops_b)));
    world.add_instance(entity, TrackedB(Arc::clone(&drops_b)));

    let later_type = if type_a < type_b { type_b } else { type_a };
    let restore_calls = Arc::new(AtomicUsize::new(0));
    if type_a < type_b {
        let drops_b = Arc::clone(&drops_b);
        let restore_calls = Arc::clone(&restore_calls);
        world.on_remove(
            type_a,
            ComponentHook {
                label: "restore_later_b",
                callback: Arc::new(move |world, entity| {
                    if restore_calls.fetch_add(1, Ordering::SeqCst) == 0 {
                        world.add_instance(entity, TrackedB(Arc::clone(&drops_b)));
                        world.add_instance(entity, TrackedB(Arc::clone(&drops_b)));
                    }
                }),
            },
        );
    } else {
        let drops_a = Arc::clone(&drops_a);
        let restore_calls = Arc::clone(&restore_calls);
        world.on_remove(
            type_b,
            ComponentHook {
                label: "restore_later_a",
                callback: Arc::new(move |world, entity| {
                    if restore_calls.fetch_add(1, Ordering::SeqCst) == 0 {
                        world.add_instance(entity, TrackedA(Arc::clone(&drops_a)));
                        world.add_instance(entity, TrackedA(Arc::clone(&drops_a)));
                    }
                }),
            },
        );
    }

    assert_eq!(
        world.remove_components_by_id(entity, &[type_a, type_b]),
        Ok(2)
    );
    assert!(world.has_component_by_id(entity, later_type));
    assert_eq!(
        world.multi_instance_map().extra_count(entity, later_type),
        0
    );
    assert_eq!(
        drops_a.load(Ordering::SeqCst),
        2 + usize::from(type_b < type_a)
    );
    assert_eq!(
        drops_b.load(Ordering::SeqCst),
        2 + usize::from(type_a < type_b)
    );
}

#[test]
fn typed_remove_hook_restoration_cancels_precomputed_cascade() {
    let mut world = World::new();
    world.register_component::<TypedRequired>("TypedRequired");
    world.register_component::<TypedDependent>("TypedDependent");
    assert!(
        world
            .component_registry_mut()
            .add_required::<TypedRequired>(
                ComponentTypeId::of::<TypedDependent>(),
                "TypedRequired",
                RemovalPolicy::Cascade,
            )
    );
    world.component_registry_mut().rebuild_required_by();
    let required = ComponentTypeId::of::<TypedRequired>();
    world.on_remove(
        required,
        ComponentHook {
            label: "restore_typed_requirement",
            callback: Arc::new(|world, entity| {
                world.add_component(entity, TypedRequired);
            }),
        },
    );
    let entity = world.spawn();
    world.add_component(entity, TypedDependent);

    assert!(world.remove_component::<TypedRequired>(entity));
    assert!(world.get_component::<TypedRequired>(entity).is_some());
    assert!(world.get_component::<TypedDependent>(entity).is_some());
}
