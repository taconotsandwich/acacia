use super::*;
use core::sync::atomic::AtomicUsize;
use core::task::Waker;

struct PendingDrop(Arc<AtomicUsize>);

impl Future for PendingDrop {
    type Output = ();

    fn poll(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<()> {
        Poll::Pending
    }
}

impl Drop for PendingDrop {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn despawn_drops_pending_futures_once_and_finishes_handles() {
    let mut world = World::new();
    crate::register_script_components(&mut world, &mut crate::NativeScriptRegistry::new()).unwrap();
    let entity = world.spawn();
    let store = Coroutines::default();
    let drops = Arc::new(AtomicUsize::new(0));
    let handle = store.spawn(ComponentTypeId::next_dynamic(), |_| {
        PendingDrop(drops.clone())
    });
    world.add_component(entity, store);
    assert_eq!(drops.load(Ordering::SeqCst), 0);
    assert!(world.despawn(entity));
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    assert_eq!(handle.status(), CoroutineStatus::Cancelled);
    assert!(!world.despawn(entity));
    assert_eq!(drops.load(Ordering::SeqCst), 1);
}

#[test]
fn clone_starts_empty_and_does_not_cancel_the_original() {
    let mut world = World::new();
    Coroutines::register(&mut world);
    let entity = world.spawn();
    let store = Coroutines::default();
    let drops = Arc::new(AtomicUsize::new(0));
    let handle = store.spawn(ComponentTypeId::next_dynamic(), |_| {
        PendingDrop(drops.clone())
    });
    world.add_component(entity, store);
    let cloned = world.clone_entity_recursive(entity, None).unwrap();
    assert!(world
        .get_component::<Coroutines>(cloned)
        .unwrap()
        .is_empty());
    world.despawn(cloned);
    assert_eq!(handle.status(), CoroutineStatus::Running);
    assert_eq!(drops.load(Ordering::SeqCst), 0);
    world.despawn(entity);
    assert_eq!(drops.load(Ordering::SeqCst), 1);
}

#[test]
fn removal_cancels_only_its_attachment_including_tasks_outside_the_store() {
    let store = Coroutines::default();
    let first = ComponentTypeId::next_dynamic();
    let second = ComponentTypeId::next_dynamic();
    let drops = Arc::new(AtomicUsize::new(0));
    let cancelled = store.spawn(first, |_| PendingDrop(drops.clone()));
    let surviving = store.spawn(second, |_| PendingDrop(drops.clone()));
    let tasks = store.take_tasks();
    store.cancel_owner(first);
    let replacement = store.spawn(first, |_| PendingDrop(drops.clone()));
    store.restore_tasks(tasks);
    assert_eq!(cancelled.status(), CoroutineStatus::Cancelled);
    assert_eq!(surviving.status(), CoroutineStatus::Running);
    assert_eq!(replacement.status(), CoroutineStatus::Running);
    assert_eq!(store.len(), 2);
    assert_eq!(drops.load(Ordering::SeqCst), 1);
}

#[test]
fn completion_and_explicit_cancellation_drop_each_future_once() {
    let store = Coroutines::default();
    let owner = ComponentTypeId::next_dynamic();
    let drops = Arc::new(AtomicUsize::new(0));
    let pending = store.spawn(owner, |_| PendingDrop(drops.clone()));
    let complete = store.spawn(owner, |_| async {});
    pending.cancel();
    let mut tasks = store.take_tasks();
    let mut context = Context::from_waker(Waker::noop());
    assert!(tasks[0].poll(&mut context).is_ready());
    assert!(tasks[1].poll(&mut context).is_ready());
    store.restore_tasks(tasks);
    assert!(store.is_empty());
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    assert_eq!(complete.status(), CoroutineStatus::Completed);
    complete.cancel();
    assert_eq!(complete.status(), CoroutineStatus::Completed);
}
