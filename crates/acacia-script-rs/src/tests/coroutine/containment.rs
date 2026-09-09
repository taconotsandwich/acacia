use alloc::boxed::Box;
use alloc::sync::Arc;
use core::future::{pending, poll_fn, Future};
use core::pin::Pin;
use core::sync::atomic::{AtomicUsize, Ordering};
use core::task::{Context, Poll};

use acacia_core::__private::sync::Mutex;

use crate::coroutine::test_support::{setup, value, Owner};
use crate::coroutine::{
    pump_coroutines, CoroutineFault, CoroutinePhase, CoroutineStatus, Coroutines,
};

struct DropCounter(Arc<AtomicUsize>);

impl Drop for DropCounter {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

struct PanickingDrop {
    count: Arc<AtomicUsize>,
    ready: bool,
}

impl Future for PanickingDrop {
    type Output = ();
    fn poll(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<()> {
        if self.ready {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}

impl Drop for PanickingDrop {
    fn drop(&mut self) {
        self.count.fetch_add(1, Ordering::SeqCst);
        panic!("task destructor failed");
    }
}

#[test]
fn poll_and_completion_drop_panics_leave_the_next_task_and_store_usable() {
    for drop_panics in [false, true] {
        let (mut world, registry, entity, cid) = setup();
        let drops = Arc::new(AtomicUsize::new(0));
        let observed = drops.clone();
        let bad = world
            .get_component::<Coroutines>(entity)
            .unwrap()
            .spawn(cid, move |_| {
                let future: Pin<Box<dyn Future<Output = ()> + Send>> = if drop_panics {
                    Box::pin(PanickingDrop {
                        count: observed,
                        ready: true,
                    })
                } else {
                    let counter = DropCounter(observed);
                    Box::pin(async move {
                        let _counter = counter;
                        panic!("task poll failed");
                    })
                };
                future
            });
        world
            .get_component::<Coroutines>(entity)
            .unwrap()
            .spawn(cid, |slot| async move {
                slot.request(|world| world.get_mut::<Owner>().unwrap().value = 9)
                    .await;
            });
        let report = pump_coroutines(&mut world, &registry, CoroutinePhase::Update);
        assert_eq!(report.completed, 1);
        assert_eq!(report.failures.len(), 1);
        assert_eq!(report.failures[0].script, Owner::name());
        assert_eq!(
            bad.status(),
            CoroutineStatus::Faulted(CoroutineFault::Panicked)
        );
        assert_eq!(drops.load(Ordering::SeqCst), 1);
        assert_eq!(value(&world, entity, cid), 9);
        assert!(world
            .get_component::<Coroutines>(entity)
            .unwrap()
            .is_empty());
    }
}

#[test]
fn despawn_drops_every_task_even_when_multiple_destructors_panic() {
    let (mut world, _, entity, cid) = setup();
    let drops = Arc::new(AtomicUsize::new(0));
    let mut handles = alloc::vec::Vec::new();
    for _ in 0..3 {
        let count = drops.clone();
        handles.push(
            world
                .get_component::<Coroutines>(entity)
                .unwrap()
                .spawn(cid, |_| PanickingDrop {
                    count,
                    ready: false,
                }),
        );
    }
    world.despawn(entity);
    assert_eq!(drops.load(Ordering::SeqCst), 3);
    for handle in handles {
        assert_eq!(
            handle.status(),
            CoroutineStatus::Faulted(CoroutineFault::Panicked)
        );
    }
}

#[test]
fn cancelling_a_wait_releases_captures_that_reference_the_same_mailbox() {
    let (mut world, registry, entity, cid) = setup();
    let drops = Arc::new(AtomicUsize::new(0));
    let counter = DropCounter(drops.clone());
    let handle = world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| {
            let co = slot.context(entity);
            let retained_context = co.clone();
            let wait = co.until(move |_| {
                let _ = (&retained_context, &counter);
                false
            });
            async move { wait.await }
        });
    pump_coroutines(&mut world, &registry, CoroutinePhase::Update);
    assert_eq!(drops.load(Ordering::SeqCst), 0);
    handle.cancel();
    pump_coroutines(&mut world, &registry, CoroutinePhase::Update);
    assert_eq!(drops.load(Ordering::SeqCst), 1);
}

#[test]
fn a_panicking_payload_destructor_cannot_escape_the_task_boundary() {
    let (mut world, registry, entity, cid) = setup();
    let drops = Arc::new(AtomicUsize::new(0));
    let count = drops.clone();
    let handle = world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |_| async move {
            std::panic::panic_any(PanickingDrop {
                count,
                ready: false,
            });
        });
    let next = world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |_| async {});
    let report = pump_coroutines(&mut world, &registry, CoroutinePhase::Update);
    assert_eq!(report.failures.len(), 1);
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    assert_eq!(
        handle.status(),
        CoroutineStatus::Faulted(CoroutineFault::Panicked)
    );
    assert_eq!(next.status(), CoroutineStatus::Completed);
}

#[test]
fn a_failed_world_request_rolls_back_its_reserved_clone_and_does_not_flush_its_destroy() {
    let (mut world, registry, entity, cid) = setup();
    let prototype = world.spawn();
    let reserved = Arc::new(Mutex::new(None));
    let output = reserved.clone();
    world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| async move {
            slot.request(move |world| {
                *output.lock() = Some(world.instantiate(prototype).unwrap());
                world.destroy(prototype);
                panic!("world request failed");
            })
            .await;
        });
    let next = world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| async move {
            slot.request(move |world| assert!(world.is_alive(prototype)))
                .await;
        });
    let report = pump_coroutines(&mut world, &registry, CoroutinePhase::Update);
    assert_eq!(report.failures.len(), 1);
    assert!(!world.is_alive(reserved.lock().unwrap()));
    assert!(world.is_alive(prototype));
    assert_eq!(next.status(), CoroutineStatus::Completed);
}

#[test]
fn self_destruction_cancels_before_the_next_continuation_or_request() {
    let (mut world, registry, entity, cid) = setup();
    let advances = Arc::new(AtomicUsize::new(0));
    let observed = advances.clone();
    let handle = world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| async move {
            let co = slot.context(entity);
            co.destroy(entity).await;
            observed.fetch_add(1, Ordering::SeqCst);
            co.with_world(|_| panic!("dead owner's request ran")).await;
        });
    let report = pump_coroutines(&mut world, &registry, CoroutinePhase::Update);
    assert_eq!(report.cancelled, 1);
    assert!(report.failures.is_empty());
    assert_eq!(handle.status(), CoroutineStatus::Cancelled);
    assert_eq!(advances.load(Ordering::SeqCst), 0);
}

#[test]
fn parked_predicate_commands_flush_before_a_concurrent_request() {
    let (mut world, registry, entity, cid) = setup();
    let target = world.spawn();
    let checked = Arc::new(AtomicUsize::new(0));
    let observed = checked.clone();
    let handle = world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| async move {
            let co = slot.context(entity);
            let mut wait = Box::pin(co.until(move |world| {
                world.destroy(target);
                false
            }));
            poll_fn(|context| {
                assert!(wait.as_mut().poll(context).is_pending());
                Poll::Ready(())
            })
            .await;
            co.with_world(move |world| {
                assert!(!world.is_alive(target));
                observed.fetch_add(1, Ordering::SeqCst);
            })
            .await;
            pending::<()>().await;
        });
    let report = pump_coroutines(&mut world, &registry, CoroutinePhase::Update);
    assert!(report.failures.is_empty());
    assert_eq!(checked.load(Ordering::SeqCst), 1);
    handle.cancel();
}

use acacia_ecs::Component;
