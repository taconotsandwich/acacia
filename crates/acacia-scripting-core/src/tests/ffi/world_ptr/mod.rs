use std::panic::{AssertUnwindSafe, catch_unwind};
use std::thread;

use acacia_ecs::world::World;

use super::*;

mod installed;
mod reentry;

#[test]
fn with_world_none_when_not_set() {
    let result = with_world(|_| 42u32);
    assert!(result.is_none());
}

#[test]
fn with_world_mut_none_when_not_set() {
    let result = with_world_mut(|_| 99u32);
    assert!(result.is_none());
}

#[test]
fn enter_world_binds_the_world_until_it_returns() {
    let mut world = World::new();

    let count = enter_world(&mut world, |_| with_world(|w| w.alive_count()));

    assert_eq!(count, Some(Some(0)));
    assert!(with_world(|_| ()).is_none());
    assert_eq!(current_world_address(), None);
}

#[test]
fn with_world_mut_allows_mutation() {
    let mut world = World::new();

    let count = enter_world(&mut world, |_| {
        with_world_mut(|w| {
            w.spawn();
        });
        with_world(|w| w.alive_count())
    });

    assert_eq!(count, Some(Some(1)));
    assert_eq!(world.alive_count(), 1);
}

#[test]
fn nested_mutable_borrow_is_rejected() {
    let mut world = World::new();

    let nested = enter_world(&mut world, |_| with_world_mut(|_| with_world_mut(|_| 1u32)));

    assert_eq!(nested, Some(Some(None)));
}

#[test]
fn shared_vs_mut_conflict_is_rejected() {
    let mut world = World::new();

    let (mut_inside_shared, shared_inside_mut) = enter_world(&mut world, |_| {
        (
            with_world(|_| with_world_mut(|_| 1u32)),
            with_world_mut(|_| with_world(|_| 2u32)),
        )
    })
    .expect("no world is bound");

    assert_eq!(mut_inside_shared, Some(None));
    assert_eq!(shared_inside_mut, Some(None));
}

#[test]
fn nested_shared_borrows_are_allowed() {
    let mut world = World::new();

    let nested = enter_world(&mut world, |_| {
        with_world(|_| with_world(|w| w.alive_count()))
    });

    assert_eq!(nested, Some(Some(Some(0))));
}

#[test]
fn enter_world_refuses_while_a_world_is_bound() {
    let mut first = World::new();
    let mut second = World::new();

    let nested = enter_world(&mut first, |_| enter_world(&mut second, |_| ()).is_none());

    assert_eq!(nested, Some(true));
}

#[test]
fn other_threads_do_not_see_the_bound_world() {
    let mut world = World::new();

    let foreign = enter_world(&mut world, |_| {
        thread::spawn(|| {
            (
                with_world(|_| ()).is_none(),
                with_world_mut(|_| ()).is_none(),
            )
        })
        .join()
        .expect("worker thread must not panic")
    });

    assert_eq!(foreign, Some((true, true)));
}

#[test]
fn host_lend_refuses_managed_access() {
    let mut world = World::new();

    let refused = enter_world(&mut world, |scope| {
        scope.with_mut(|_| {
            (
                with_world(|_| ()).is_none(),
                with_world_mut(|_| ()).is_none(),
            )
        })
    });

    assert_eq!(refused, Some((true, true)));
}

#[test]
fn crossing_from_a_host_lend_reenters_the_world() {
    let mut world = World::new();

    let alive = enter_world(&mut world, |scope| {
        scope.with_mut(|world| {
            let reentered = cross_world(world, || {
                with_world_mut(|world| {
                    world.spawn();
                })
            });
            assert_eq!(reentered, Some(()));
            world.spawn();
        });
        with_world(|world| world.alive_count())
    });

    assert_eq!(alive, Some(Some(2)));
}

#[test]
fn crossing_from_a_managed_borrow_refuses_reentry() {
    let mut world = World::new();

    let reentered = enter_world(&mut world, |_| {
        with_world_mut(|world| cross_world(world, || with_world(|_| ()).is_some()))
    });

    assert_eq!(reentered, Some(Some(false)));
}

#[test]
fn crossing_for_an_unbound_world_leaves_the_frames_alone() {
    let mut bound = World::new();
    let mut other = World::new();

    let reached = enter_world(&mut bound, |_| {
        let bound_address = current_world_address();
        cross_world(&mut other, || current_world_address() == bound_address)
    });

    assert_eq!(reached, Some(true));
    assert!(cross_world(&mut other, || with_world(|_| ()).is_none()));
}

#[test]
fn active_world_lend_lets_crossings_reenter() {
    let mut world = World::new();

    let reentered = enter_world(&mut world, |_| {
        with_active_world(|world| cross_world(world, || with_world_mut(|world| world.spawn())))
    });

    assert!(matches!(reentered, Some(Some(Some(_)))));
    assert_eq!(world.alive_count(), 1);
}

#[test]
fn world_access_block_blocks_reentrant_mutable_access() {
    let mut world = World::new();

    let result = enter_world(&mut world, |_| {
        with_world_access_blocked(|| with_world_mut(|world| world.spawn()))
    });

    assert_eq!(result, Some(Some(None)));
    assert_eq!(world.alive_count(), 0);
}

#[test]
fn world_access_block_runs_without_a_bound_world_or_under_a_host_lend() {
    assert_eq!(with_world_access_blocked(|| 1), Some(1));

    let mut world = World::new();
    let under_host = enter_world(&mut world, |scope| {
        scope.with_mut(|_| with_world_access_blocked(|| with_world(|_| ()).is_none()))
    });
    let under_borrow = enter_world(&mut world, |_| {
        with_world_mut(|_| with_world_access_blocked(|| ()).is_none())
    });

    assert_eq!(under_host, Some(Some(true)));
    assert_eq!(under_borrow, Some(Some(true)));
}

#[test]
fn enter_world_unbinds_during_unwind() {
    let mut world = World::new();

    let result = catch_unwind(AssertUnwindSafe(|| {
        enter_world(&mut world, |scope| {
            scope.with_mut(|world| {
                cross_world(world, || {
                    assert!(with_world(|_| ()).is_some());
                    panic!("force unwind");
                })
            })
        })
    }));

    assert!(result.is_err());
    assert!(with_world(|_| ()).is_none());
    assert!(enter_world(&mut world, |_| ()).is_some());
}
