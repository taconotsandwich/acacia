use std::panic::{AssertUnwindSafe, catch_unwind};
use std::thread;

use acacia_ecs::world::World;

use super::*;

mod reentry;

#[test]
fn with_world_none_when_not_set() {
    clear_world_ptr();
    let result = with_world(|_| 42u32);
    assert!(result.is_none());
}

#[test]
fn with_world_mut_none_when_not_set() {
    clear_world_ptr();
    let result = with_world_mut(|_| 99u32);
    assert!(result.is_none());
}

#[test]
fn set_and_use_world_ptr() {
    let mut world = World::new();
    assert!(set_world_ptr(&mut world as *mut World));

    let count = with_world(|w| w.alive_count());
    assert_eq!(count, Some(0));

    assert!(clear_world_ptr());
    assert!(with_world(|_| ()).is_none());
}

#[test]
fn with_world_mut_allows_mutation() {
    let mut world = World::new();
    assert!(set_world_ptr(&mut world as *mut World));

    with_world_mut(|w| {
        w.spawn();
    });

    let count = with_world(|w| w.alive_count());
    assert_eq!(count, Some(1));

    clear_world_ptr();
}

#[test]
fn nested_mutable_borrow_is_rejected() {
    clear_world_ptr();
    let mut world = World::new();
    assert!(set_world_ptr(&mut world as *mut World));

    let nested = with_world_mut(|_| with_world_mut(|_| 1u32));

    assert_eq!(nested, Some(None));
    assert!(clear_world_ptr());
}

#[test]
fn shared_vs_mut_conflict_is_rejected() {
    clear_world_ptr();
    let mut world = World::new();
    assert!(set_world_ptr(&mut world as *mut World));

    let mut_inside_shared = with_world(|_| with_world_mut(|_| 1u32));
    assert_eq!(mut_inside_shared, Some(None));

    let shared_inside_mut = with_world_mut(|_| with_world(|_| 2u32));
    assert_eq!(shared_inside_mut, Some(None));

    assert!(clear_world_ptr());
}

#[test]
fn cross_thread_mutable_borrow_is_rejected() {
    clear_world_ptr();
    let mut world = World::new();
    let ptr = &mut world as *mut World;
    let ptr_addr = ptr as usize;
    assert!(set_world_ptr(ptr));

    let nested = with_world_mut(|_| {
        thread::spawn(move || {
            let ptr = ptr_addr as *mut World;
            assert!(set_world_ptr(ptr));
            let result = with_world_mut(|_| 1u32);
            assert!(clear_world_ptr());
            result
        })
        .join()
        .expect("worker thread must not panic")
    });

    assert_eq!(nested, Some(None));
    assert!(clear_world_ptr());
}

#[test]
fn cross_thread_shared_borrow_blocks_mutable_borrow() {
    clear_world_ptr();
    let mut world = World::new();
    let ptr = &mut world as *mut World;
    let ptr_addr = ptr as usize;
    assert!(set_world_ptr(ptr));

    let nested = with_world(|_| {
        thread::spawn(move || {
            let ptr = ptr_addr as *mut World;
            assert!(set_world_ptr(ptr));
            let result = with_world_mut(|_| 1u32);
            assert!(clear_world_ptr());
            result
        })
        .join()
        .expect("worker thread must not panic")
    });

    assert_eq!(nested, Some(None));
    assert!(clear_world_ptr());
}

#[test]
fn nested_shared_borrows_are_allowed() {
    clear_world_ptr();
    let mut world = World::new();
    assert!(set_world_ptr(&mut world as *mut World));

    let nested = with_world(|_| with_world(|w| w.alive_count()));

    assert_eq!(nested, Some(Some(0)));
    assert!(clear_world_ptr());
}

#[test]
fn set_world_ptr_refuses_overwrite_while_active() {
    clear_world_ptr();
    let mut first = World::new();
    let mut second = World::new();

    assert!(set_world_ptr(&mut first as *mut World));
    assert!(!set_world_ptr(&mut first as *mut World));
    assert!(!set_world_ptr(&mut second as *mut World));
    assert!(clear_world_ptr());
}

#[test]
fn clear_world_ptr_refuses_active_borrow() {
    clear_world_ptr();
    let mut world = World::new();
    assert!(set_world_ptr(&mut world as *mut World));

    let cleared = with_world(|_| clear_world_ptr());

    assert_eq!(cleared, Some(false));
    assert!(with_world(|_| ()).is_some());
    assert!(clear_world_ptr());
}

#[test]
fn claimed_world_context_blocks_clear_replacement_and_foreign_installation() {
    clear_world_ptr();
    let mut world = World::new();
    let ptr = &mut world as *mut World;
    let ptr_addr = ptr as usize;
    let mut claim = unsafe { claim_world_ptr(ptr) }.expect("claim world pointer");

    assert!(!clear_world_ptr());
    assert!(!set_world_ptr(std::ptr::null_mut()));
    assert!(
        !thread::spawn(move || set_world_ptr(ptr_addr as *mut World))
            .join()
            .expect("foreign install check must not panic")
    );
    assert_eq!(with_world(|_| claim.try_clear_context()), Some(false));
    assert!(is_active_world_ptr(ptr));

    assert!(claim.try_clear_context());
    assert!(!has_active_world_ptr());
    assert!(!set_world_ptr(ptr));
    drop(claim);
    assert!(set_world_ptr(ptr));
    assert!(clear_world_ptr());
}

#[test]
fn world_access_block_blocks_reentrant_mutable_access() {
    clear_world_ptr();
    let mut world = World::new();
    assert!(set_world_ptr(&mut world as *mut World));

    let result = with_world_access_blocked(|| with_world_mut(|world| world.spawn()));

    assert_eq!(result, Some(None));
    assert_eq!(with_world(|world| world.alive_count()), Some(0));
    assert!(clear_world_ptr());
}

#[test]
fn guard_clears_world_ptr_on_drop() {
    clear_world_ptr();
    let mut world = World::new();

    {
        let _guard = enter_world_ptr(&mut world as *mut World).expect("guard must enter");
        assert!(with_world(|_| ()).is_some());
    }

    assert!(with_world(|_| ()).is_none());
}

#[test]
fn guard_clears_world_ptr_during_unwind() {
    clear_world_ptr();
    let mut world = World::new();

    let result = catch_unwind(AssertUnwindSafe(|| {
        let _guard = enter_world_ptr(&mut world as *mut World).expect("guard must enter");
        assert!(with_world(|_| ()).is_some());
        panic!("force unwind");
    }));

    assert!(result.is_err());
    assert!(with_world(|_| ()).is_none());
}
