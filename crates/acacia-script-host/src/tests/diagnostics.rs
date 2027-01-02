use super::*;
use acacia_core::engine::EntityBits;
use core::sync::atomic::{AtomicUsize, Ordering};

fn emit(world: &World) {
    notify(
        WorldAccess::from_shared(world),
        "game::Failure",
        crate::mask::Callback::FixedUpdate.trait_name(),
        Entity::new(7, 2),
    );
}

#[test]
fn optional_observers_restore_previous_scopes_and_carry_dispatch_context() {
    let mut world = World::new();
    let mut time = acacia_app::engine::TimeState::new().into_time();
    let state = acacia_app::engine::TimeState::of_mut(&mut time);
    state.set_frame_count(42);
    state.set_total_secs(1.25);
    world.insert_resource(time);
    let seen = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&seen);
    let first = install_fault_observer(
        &mut world,
        Arc::new(move |fault| {
            assert_eq!(fault.script_name, "game::Failure");
            assert_eq!(fault.callback, crate::mask::Callback::FixedUpdate.trait_name());
            assert_eq!(fault.entity, Entity::new(7, 2));
            assert_eq!(fault.frame, Some(42));
            assert_eq!(fault.elapsed_secs, Some(1.25));
            count.fetch_add(1, Ordering::SeqCst);
        }),
    );
    emit(&world);
    let replacement_count = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&replacement_count);
    let second = install_fault_observer(
        &mut world,
        Arc::new(move |_| {
            count.fetch_add(1, Ordering::SeqCst);
        }),
    );
    emit(&world);
    assert_eq!(seen.load(Ordering::SeqCst), 1);
    assert_eq!(replacement_count.load(Ordering::SeqCst), 1);
    drop(second);
    emit(&world);
    assert_eq!(seen.load(Ordering::SeqCst), 2);
    drop(first);
    emit(&world);
    assert_eq!(seen.load(Ordering::SeqCst), 2);
}

#[test]
fn a_fault_observer_panic_is_contained_and_does_not_poison_later_delivery() {
    let mut world = World::new();
    let guard = install_fault_observer(&mut world, Arc::new(|_| panic!("observer fault")));
    emit(&world);
    emit(&world);
    drop(guard);
    let seen = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&seen);
    let _guard = install_fault_observer(
        &mut world,
        Arc::new(move |_| {
            count.fetch_add(1, Ordering::SeqCst);
        }),
    );
    emit(&world);
    assert_eq!(seen.load(Ordering::SeqCst), 1);
}

#[test]
fn a_world_without_an_observer_does_not_allocate_a_diagnostic_resource() {
    let world = World::new();
    emit(&world);
    assert!(world.get_resource::<FaultObservers>().is_none());
}
