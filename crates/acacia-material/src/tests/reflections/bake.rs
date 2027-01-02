use super::*;
use acacia_core::engine::EntityBits;

#[test]
fn requests_have_distinct_tickets_and_cancellation_does_not_publish_data() {
    let mut world = World::new();
    world.insert_resource(ReflectionBakeRequests::default());
    let entity = Entity::new(1, 1);
    let first = world.resource_mut::<ReflectionBakeRequests>().request(entity).unwrap();
    let second = world.resource_mut::<ReflectionBakeRequests>().request(entity).unwrap();
    assert_ne!(first.id, second.id);
    first.cancel();
    let mut pending = take_requests(&mut world);
    let cancelled = pending.pop_front().unwrap();
    assert!(cancelled.cancelled());
    cancelled.finish(Err(ReflectionBakeError::Cancelled));
    assert!(matches!(
        first.events.try_recv().unwrap(),
        ReflectionBakeEvent::Finished(Err(ReflectionBakeError::Cancelled))
    ));
    let live = pending.pop_front().unwrap();
    assert!(!live.cancelled());
    live.finish(Err(ReflectionBakeError::Bake("capture failed".into())));
    assert!(matches!(
        second.events.try_recv().unwrap(),
        ReflectionBakeEvent::Finished(Err(ReflectionBakeError::Bake(_)))
    ));
    assert!(take_requests(&mut world).is_empty());
}

#[test]
fn dropped_ticket_cancels_and_unavailable_capture_returns_a_terminal_error() {
    let mut world = World::new();
    world.insert_resource(ReflectionBakeRequests::default());
    let dropped = world
        .resource_mut::<ReflectionBakeRequests>()
        .request(Entity::new(1, 1))
        .unwrap();
    drop(dropped);
    assert!(take_requests(&mut world).pop_front().unwrap().cancelled());
    let live = world
        .resource_mut::<ReflectionBakeRequests>()
        .request(Entity::new(2, 1))
        .unwrap();
    fail_queued(&mut world, "capture unavailable");
    assert!(
        matches!(live.events.try_recv().unwrap(), ReflectionBakeEvent::Finished(Err(ReflectionBakeError::Bake(message))) if message == "capture unavailable")
    );
}

#[test]
fn request_returns_ids_exhausted_when_counter_overflows() {
    let mut requests = ReflectionBakeRequests {
        next_id: u64::MAX,
        pending: VecDeque::new(),
    };
    let error = requests.request(Entity::new(1, 1)).err();
    assert_eq!(error, Some(ReflectionBakeRequestError::RequestIdsExhausted));
}

struct PendingReadback(std::rc::Rc<std::cell::Cell<bool>>);
impl Future for PendingReadback {
    type Output = Result<ReflectionProbeData, ReflectionBakeReadbackError>;
    fn poll(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Self::Output> {
        Poll::Pending
    }
}
impl Drop for PendingReadback {
    fn drop(&mut self) {
        self.0.set(true);
    }
}

#[test]
fn non_send_readback_cancellation_drops_only_its_own_future_on_the_render_thread() {
    let first_dropped = std::rc::Rc::new(std::cell::Cell::new(false));
    let second_dropped = std::rc::Rc::new(std::cell::Cell::new(false));
    let mut first = Readback::retain(Box::pin(PendingReadback(first_dropped.clone())));
    let mut second = Readback::retain(Box::pin(PendingReadback(second_dropped.clone())));
    assert!(first.poll().is_pending());
    drop(first);
    assert!(first_dropped.get());
    assert!(!second_dropped.get());
    assert!(second.poll().is_pending());
    drop(second);
    assert!(second_dropped.get());
    retire_readbacks();
    READBACKS.with(|readbacks| assert!(readbacks.borrow().is_empty()));
}

#[test]
fn detached_readback_retires_on_its_owner_without_moving_the_non_send_future() {
    let dropped = std::rc::Rc::new(std::cell::Cell::new(false));
    let mut readback = Readback::retain(Box::pin(PendingReadback(dropped.clone())));
    std::thread::spawn(move || {
        assert!(matches!(
            readback.poll(),
            Poll::Ready(Err(ReflectionBakeReadbackError::WrongThread))
        ));
        drop(readback);
    })
    .join()
    .unwrap();
    assert!(!dropped.get(), "a different thread cannot touch the non-Send future");
    retire_readbacks();
    assert!(dropped.get());
    READBACKS.with(|readbacks| assert!(readbacks.borrow().is_empty()));
}
