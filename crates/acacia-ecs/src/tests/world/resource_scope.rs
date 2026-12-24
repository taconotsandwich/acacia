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
                .resource_scope::<Counter, _>(|world, mut counter| {
                    assert!(world.get_resource::<Counter>().is_none());
                    counter.0 += 1;
                })
                .unwrap();
        }
    });
    assert_eq!(allocations, 0);
    assert_eq!(address, (&*world.resource::<Counter>()) as *const Counter);
    assert_eq!(world.resource::<Counter>().0, 100);
    assert_eq!(world.resources().clone_cloneable().borrow::<Counter>().unwrap().0, 100);
}

#[test]
fn panic_restores_the_original_resource() {
    let mut world = World::new();
    world.insert_resource(Counter(0));
    let result = catch_unwind(AssertUnwindSafe(|| {
        world.resource_scope::<Counter, _>(|_, mut counter| {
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

#[test]
fn a_scope_that_writes_changes_its_resource_only() {
    #[derive(Clone)]
    struct Other;
    impl Resource for Other {}

    let mut world = World::new();
    world.insert_resource(Counter(0));
    world.insert_resource(Other);
    let changed_at = |world: &World| {
        let counter = world.resources().borrow_with_change::<Counter>().unwrap().1;
        let other = world.resources().borrow_with_change::<Other>().unwrap().1;
        (counter, other)
    };
    let before = changed_at(&world);
    let read = world.resource_scope::<Counter, _>(|_, counter| counter.0).unwrap();
    assert_eq!(read, 0);
    assert_eq!(changed_at(&world), before);
    world
        .resource_scope::<Counter, _>(|_, mut counter| counter.0 = 1)
        .unwrap();
    let after = changed_at(&world);
    assert!(after.0 > before.0);
    assert_eq!(after.1, before.1);
}

#[test]
fn a_write_before_a_panic_still_counts() {
    let mut world = World::new();
    world.insert_resource(Counter(0));
    let changed_at = |world: &World| world.resources().borrow_with_change::<Counter>().unwrap().1;
    let before = changed_at(&world);
    let result = catch_unwind(AssertUnwindSafe(|| {
        world.resource_scope::<Counter, _>(|_, mut counter| {
            counter.0 = 1;
            panic!("callback failed");
        });
    }));
    assert!(result.is_err());
    assert!(changed_at(&world) > before);
}
