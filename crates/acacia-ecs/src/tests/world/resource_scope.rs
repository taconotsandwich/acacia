use super::*;
use acacia_benchmark_support::allocations_during;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

#[derive(Clone)]
struct Counter(u32);
impl Resource for Counter {}

#[test]
fn scoped_resource_preserves_allocation_and_clone_metadata() {
    let mut world = World::new();
    world.insert_resource_cloneable(Counter(0));
    let address = {
        let resource = world.resource::<Counter>();
        core::ptr::from_ref(&*resource)
    };
    let (_, allocations) = allocations_during(|| {
        for _ in 0..100 {
            world
                .resource_scope::<Counter, _>(|world, counter| {
                    assert!(world.get_resource::<Counter>().is_none());
                    counter.0 += 1;
                })
                .unwrap();
        }
    });
    assert_eq!(allocations, 0);
    assert_eq!(address, (&*world.resource::<Counter>()) as *const Counter);
    assert_eq!(world.resource::<Counter>().0, 100);
    assert_eq!(
        world
            .resources()
            .clone_cloneable()
            .borrow::<Counter>()
            .unwrap()
            .0,
        100
    );
}

#[test]
fn panic_restores_the_original_resource() {
    let mut world = World::new();
    world.insert_resource(Counter(0));
    let result = catch_unwind(AssertUnwindSafe(|| {
        world.resource_scope::<Counter, _>(|_, counter| {
            counter.0 = 42;
            panic!("callback failed");
        });
    }));
    assert!(result.is_err());
    assert_eq!(world.resource::<Counter>().0, 42);
}

#[test]
fn conflicting_insertion_is_reported_after_restoring_the_original() {
    let mut world = World::new();
    world.insert_resource(Counter(1));
    let result = catch_unwind(AssertUnwindSafe(|| {
        world.resource_scope::<Counter, _>(|world, _| world.insert_resource(Counter(9)));
    }));
    assert!(result.is_err());
    assert_eq!(world.resource::<Counter>().0, 1);
}

#[test]
fn absent_resource_does_not_run_the_scope() {
    let mut world = World::new();
    let result = world.resource_scope::<Counter, _>(|_, _| panic!("missing resource"));
    assert_eq!(result, None::<()>);
}
