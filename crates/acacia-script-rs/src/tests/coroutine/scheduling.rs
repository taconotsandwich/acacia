use crate::coroutine::test_support::setup;
use crate::coroutine::{
    pump_coroutines, CoroutinePhase, CoroutineScheduling, CoroutineStatus, Coroutines,
    WaitCondition,
};
use crate::TimeResource;
use acacia_core::__private::sync::Mutex;
use alloc::sync::Arc;
use core::future::{poll_fn, Future};
use core::pin::Pin;
use core::sync::atomic::{AtomicUsize, Ordering};
use core::task::{Context, Poll, Waker};

#[test]
fn sleeping_tasks_keep_queryable_waits_without_repolling_futures() {
    let (mut world, registry, entity, cid) = setup();
    world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| async move {
            slot.context(entity).seconds(10.0).await;
        });
    assert_eq!(
        pump_coroutines(&mut world, &registry, CoroutinePhase::Update).polls,
        1
    );
    for frame in 1..10 {
        world
            .get_resource_mut::<TimeResource>()
            .unwrap()
            .frame_count = frame;
        assert_eq!(
            pump_coroutines(&mut world, &registry, CoroutinePhase::Update).polls,
            0
        );
    }
    let rows = world
        .get_resource::<CoroutineScheduling>()
        .unwrap()
        .snapshots();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].entity, entity);
    assert_eq!(rows[0].waits.len(), 1);
    assert_eq!(rows[0].waits[0].condition, WaitCondition::Seconds(7.75));
}

#[test]
fn external_wakes_resume_a_custom_future_once() {
    let (mut world, registry, entity, cid) = setup();
    let saved = Arc::new(Mutex::new(None::<Waker>));
    let slot = saved.clone();
    let polls = Arc::new(AtomicUsize::new(0));
    let count = polls.clone();
    let handle = world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |_| {
            poll_fn(move |cx| {
                if count.fetch_add(1, Ordering::SeqCst) == 0 {
                    *slot.lock() = Some(cx.waker().clone());
                    Poll::Pending
                } else {
                    Poll::Ready(())
                }
            })
        });
    pump_coroutines(&mut world, &registry, CoroutinePhase::Update);
    for _ in 0..4 {
        assert_eq!(
            pump_coroutines(&mut world, &registry, CoroutinePhase::Update).polls,
            0
        );
    }
    saved.lock().take().unwrap().wake();
    pump_coroutines(&mut world, &registry, CoroutinePhase::Update);
    assert_eq!(polls.load(Ordering::SeqCst), 2);
    assert_eq!(handle.status(), CoroutineStatus::Completed);
}

#[test]
fn a_wake_during_poll_is_not_lost() {
    let (mut world, registry, entity, cid) = setup();
    let mut first = true;
    let handle = world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |_| {
            poll_fn(move |cx| {
                if first {
                    first = false;
                    cx.waker().wake_by_ref();
                    Poll::Pending
                } else {
                    Poll::Ready(())
                }
            })
        });
    pump_coroutines(&mut world, &registry, CoroutinePhase::Update);
    assert_eq!(handle.status(), CoroutineStatus::Running);
    pump_coroutines(&mut world, &registry, CoroutinePhase::EndOfFrame);
    assert_eq!(handle.status(), CoroutineStatus::Completed);
}

struct ChildWake {
    root: Waker,
    count: Arc<AtomicUsize>,
}
impl alloc::task::Wake for ChildWake {
    fn wake(self: Arc<Self>) {
        self.count.fetch_add(1, Ordering::SeqCst);
        self.root.wake_by_ref();
    }
}

#[test]
fn concurrent_waits_wake_their_own_combinator_registrations() {
    let (mut world, registry, entity, cid) = setup();
    let counts = [Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0))];
    let observed = counts.clone();
    let handle = world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| async move {
            let co = slot.context(entity);
            let mut waits = [co.next_frame(), co.next_frame()];
            poll_fn(move |cx| {
                let mut ready = 0;
                for i in 0..2 {
                    let waker = Waker::from(Arc::new(ChildWake {
                        root: cx.waker().clone(),
                        count: observed[i].clone(),
                    }));
                    if Pin::new(&mut waits[i])
                        .poll(&mut Context::from_waker(&waker))
                        .is_ready()
                    {
                        ready += 1;
                    }
                }
                if ready == 2 {
                    Poll::Ready(())
                } else {
                    Poll::Pending
                }
            })
            .await;
        });
    pump_coroutines(&mut world, &registry, CoroutinePhase::Update);
    assert_eq!(
        world
            .get_resource::<CoroutineScheduling>()
            .unwrap()
            .snapshots()[0]
            .waits
            .len(),
        2
    );
    world
        .get_resource_mut::<TimeResource>()
        .unwrap()
        .frame_count = 1;
    pump_coroutines(&mut world, &registry, CoroutinePhase::Update);
    assert_eq!(handle.status(), CoroutineStatus::Completed);
    assert_eq!(counts.map(|count| count.load(Ordering::SeqCst)), [1, 1]);
}

#[test]
fn spawning_while_disabled_preserves_the_initial_resume() {
    let (mut world, registry, entity, cid) = setup();
    crate::lifecycle::states_mut(&mut world).set_enabled(entity, cid, false);
    let handle = world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |_| async {});
    pump_coroutines(&mut world, &registry, CoroutinePhase::Update);
    assert_eq!(handle.status(), CoroutineStatus::Running);
    crate::lifecycle::states_mut(&mut world).set_enabled(entity, cid, true);
    pump_coroutines(&mut world, &registry, CoroutinePhase::Update);
    assert_eq!(handle.status(), CoroutineStatus::Completed);
}
