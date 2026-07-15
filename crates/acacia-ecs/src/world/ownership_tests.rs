use std::mem::{size_of, ManuallyDrop};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use acacia_core::{ComponentTypeId, RemovalPolicy};

use super::{ComponentHook, World};

struct TrackedValue {
    value: u32,
    drops: Arc<AtomicUsize>,
    panic_on_drop: bool,
}

struct ReplacementMarker;

struct DropZst;

struct TrackedA(Arc<AtomicUsize>);

struct TrackedB(Arc<AtomicUsize>);

#[derive(Default)]
struct TypedRequired;

#[derive(Default)]
struct TypedDependent;

static DROP_ZST_DROPS: AtomicUsize = AtomicUsize::new(0);

impl Drop for DropZst {
    fn drop(&mut self) {
        DROP_ZST_DROPS.fetch_add(1, Ordering::SeqCst);
    }
}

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
    assert!(world.iter_all_instances::<TrackedValue>().is_empty());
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
    assert!(world.iter_all_instances::<TrackedValue>().is_empty());

    world.add_component(entity, TrackedValue::new(3, &replacement_drops));
    assert_eq!(world.get_instances::<TrackedValue>(entity).len(), 1);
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
    assert!(world.iter_all_instances::<TrackedValue>().is_empty());

    world.add_component(entity, TrackedValue::new(3, &drops));
    assert!(world.remove_component::<TrackedValue>(entity));
    assert_eq!(world.hook_depth, 0);
    assert_eq!(drops.load(Ordering::SeqCst), 3);
}

#[test]
fn drop_bearing_world_aliases_are_rejected_before_mutation() {
    let drops = Arc::new(AtomicUsize::new(0));
    {
        let mut world = world_with_tracked_value();
        let type_id = ComponentTypeId::of::<TrackedValue>();
        let source = world.spawn();
        let target = world.spawn();
        world.add_component(source, TrackedValue::new(7, &drops));
        let data = world
            .get_component_ptr_by_id(source, type_id)
            .expect("source component");

        let same_slot =
            unsafe { world.add_component_by_id(source, type_id, data, size_of::<TrackedValue>()) };
        let other_entity =
            unsafe { world.add_component_by_id(target, type_id, data, size_of::<TrackedValue>()) };
        let extra =
            unsafe { world.add_instance_by_id(source, type_id, data, size_of::<TrackedValue>()) };

        assert_eq!(same_slot, Err("component data aliases world storage"));
        assert_eq!(other_entity, Err("component data aliases world storage"));
        assert_eq!(extra, Err("component data aliases world storage"));
        assert_eq!(
            world
                .get_component::<TrackedValue>(source)
                .expect("source remains")
                .value,
            7
        );
        assert!(world.get_component::<TrackedValue>(target).is_none());
        assert_eq!(world.get_instances::<TrackedValue>(source).len(), 1);
        assert_eq!(drops.load(Ordering::SeqCst), 0);
    }
    assert_eq!(drops.load(Ordering::SeqCst), 1);
}

#[test]
fn overwrite_old_drop_panic_leaves_new_value_singly_owned() {
    let mut world = world_with_tracked_value();
    let type_id = ComponentTypeId::of::<TrackedValue>();
    let old_drops = Arc::new(AtomicUsize::new(0));
    let new_drops = Arc::new(AtomicUsize::new(0));
    let entity = world.spawn();
    world.add_component(entity, TrackedValue::panicking(1, &old_drops));
    let incoming = ManuallyDrop::new(TrackedValue::new(2, &new_drops));

    let result = catch_unwind(AssertUnwindSafe(|| unsafe {
        let _ = world.add_component_by_id(
            entity,
            type_id,
            (&*incoming as *const TrackedValue).cast::<u8>(),
            size_of::<TrackedValue>(),
        );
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
    assert!(world.iter_all_instances::<TrackedValue>().is_empty());
}

#[test]
fn raw_extra_is_world_owned_when_add_hook_panics() {
    let mut world = world_with_tracked_value();
    let type_id = ComponentTypeId::of::<TrackedValue>();
    let base_drops = Arc::new(AtomicUsize::new(0));
    let extra_drops = Arc::new(AtomicUsize::new(0));
    let entity = world.spawn();
    world.add_component(entity, TrackedValue::new(1, &base_drops));
    world.on_add(
        type_id,
        ComponentHook {
            label: "panic_adding_extra",
            callback: Arc::new(|_world, _entity| {
                panic!("intentional add hook panic");
            }),
        },
    );
    let incoming = ManuallyDrop::new(TrackedValue::new(2, &extra_drops));

    let result = catch_unwind(AssertUnwindSafe(|| unsafe {
        let _ = world.add_instance_by_id(
            entity,
            type_id,
            (&*incoming as *const TrackedValue).cast::<u8>(),
            size_of::<TrackedValue>(),
        );
    }));

    assert!(result.is_err());
    assert_eq!(world.hook_depth, 0);
    assert_eq!(world.multi_instance_map().extra_count(entity, type_id), 1);
    assert_eq!(extra_drops.load(Ordering::SeqCst), 0);
    assert!(world.remove_component::<TrackedValue>(entity));
    assert_eq!(base_drops.load(Ordering::SeqCst), 1);
    assert_eq!(extra_drops.load(Ordering::SeqCst), 1);
}

#[test]
fn drop_zst_world_alias_is_rejected() {
    DROP_ZST_DROPS.store(0, Ordering::SeqCst);
    let mut world = World::new();
    let type_id = world.register_component::<DropZst>("DropZst");
    let entity = world.spawn();
    world.add_component(entity, DropZst);
    let data = world
        .get_component_ptr_by_id(entity, type_id)
        .expect("drop ZST component");

    let overwrite = unsafe { world.add_component_by_id(entity, type_id, data, 0) };
    let extra = unsafe { world.add_instance_by_id(entity, type_id, data, 0) };

    assert_eq!(overwrite, Err("component data aliases world storage"));
    assert_eq!(extra, Err("component data aliases world storage"));
    assert_eq!(DROP_ZST_DROPS.load(Ordering::SeqCst), 0);
    drop(world);
    assert_eq!(DROP_ZST_DROPS.load(Ordering::SeqCst), 1);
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
    world
        .component_registry_mut()
        .get_mut(ComponentTypeId::of::<TypedDependent>())
        .expect("dependent registered")
        .add_required::<TypedRequired>("TypedRequired", RemovalPolicy::Cascade);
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
