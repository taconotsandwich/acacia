use acacia_benchmark_support::allocations_during;
use acacia_core::{ComponentTypeId, DropFn};
use alloc::{boxed::Box, sync::Arc, vec::Vec};
use core::{
    alloc::Layout,
    panic::AssertUnwindSafe,
    sync::atomic::{AtomicUsize, Ordering},
};
use std::panic::{catch_unwind, resume_unwind};

use crate::{World, world::ComponentHook};

fn remove_nine_components_with_panicking_hook(panic_index: usize) -> usize {
    let mut world = World::new();
    let entity = world.spawn();
    let drops = Arc::new(AtomicUsize::new(0));
    let ids: Vec<_> = (0..9)
        .map(|_| {
            let id = ComponentTypeId::next_dynamic();
            let drops = Arc::clone(&drops);
            let drop_fn = DropFn::new(Layout::new::<u32>(), move |_| {
                drops.fetch_add(1, Ordering::SeqCst);
            });
            world.component_registry_mut().register_by_id(
                id,
                Layout::new::<u32>(),
                Some(drop_fn),
                None,
                "RemovalTracked",
            );
            world.add_instance_by_id(entity, id, &1u32.to_ne_bytes()).unwrap();
            world.add_instance_by_id(entity, id, &2u32.to_ne_bytes()).unwrap();
            id
        })
        .collect();
    world.on_remove(
        ids[panic_index],
        ComponentHook {
            label: "abort_removal",
            callback: Arc::new(|_, _| resume_unwind(Box::new("remove hook"))),
        },
    );

    let (result, allocations) =
        allocations_during(|| catch_unwind(AssertUnwindSafe(|| world.remove_components_by_id(entity, &ids))));
    let payload = result.expect_err("remove hook must unwind");
    assert_eq!(payload.downcast_ref::<&str>(), Some(&"remove hook"));
    assert!(world.is_alive(entity));
    for id in ids {
        assert!(!world.has_component_by_id(entity, id));
        assert_eq!(world.multi_instance_map().extra_count(entity, id), 0);
    }
    assert_eq!(drops.load(Ordering::SeqCst), 18);
    drop(world);
    assert_eq!(drops.load(Ordering::SeqCst), 18);
    allocations
}

#[test]
fn removal_hook_cleanup_keeps_eight_remaining_columns_inline() {
    let eight_remaining = remove_nine_components_with_panicking_hook(0);
    let seven_remaining = remove_nine_components_with_panicking_hook(1);
    assert_eq!(eight_remaining, seven_remaining);
}
