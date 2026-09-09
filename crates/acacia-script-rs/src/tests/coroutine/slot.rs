use super::*;
use alloc::vec;
use alloc::vec::Vec;
use core::task::Waker;

use acacia_ecs::{World, WorldAccess};

fn with_context(run: impl FnOnce(&mut ScriptCtx<'_>)) {
    let mut world = World::new();
    let entity = world.spawn();
    let registry = crate::NativeScriptRegistry::new();
    let seams = registry.seams();
    run(&mut ScriptCtx::new(
        entity,
        0.25,
        0.02,
        1.0,
        WorldAccess::from_shared(&world),
        &seams,
    ));
}

fn poll<R>(request: &mut WorldRequest<R>) -> Poll<R> {
    Pin::new(request).poll(&mut Context::from_waker(Waker::noop()))
}

#[test]
fn owned_generic_results_survive_the_servicing_context() {
    let slot = WorldRequestSlot::default();
    let mut request = slot.request(|context| vec![context.delta_time(), 7.0]);
    assert!(poll(&mut request).is_pending());
    with_context(|context| assert!(slot.service(context)));
    assert_eq!(poll(&mut request), Poll::Ready(vec![0.25, 7.0]));
}

#[test]
fn concurrent_requests_are_fifo_and_keep_separate_typed_responses() {
    let slot = WorldRequestSlot::default();
    let order = Arc::new(Mutex::new(Vec::new()));
    let first_order = order.clone();
    let mut first = slot.request(move |_| {
        first_order.lock().push(1);
        Some(17_u32)
    });
    let second_order = order.clone();
    let mut second = slot.request(move |_| {
        second_order.lock().push(2);
        false
    });
    assert!(poll(&mut first).is_pending());
    assert!(poll(&mut second).is_pending());
    with_context(|context| {
        assert!(slot.service(context));
        assert_eq!(poll(&mut first), Poll::Ready(Some(17)));
        assert!(poll(&mut second).is_pending());
        assert!(slot.service(context));
        assert!(!slot.service(context));
    });
    assert_eq!(poll(&mut second), Poll::Ready(false));
    assert_eq!(*order.lock(), vec![1, 2]);
}

#[test]
fn dropping_a_queued_request_suppresses_its_world_operation() {
    let slot = WorldRequestSlot::default();
    let mut request = slot.request(|_| panic!("cancelled request executed"));
    assert!(poll(&mut request).is_pending());
    drop(request);
    with_context(|context| assert!(!slot.service(context)));
}

#[test]
fn request_execution_can_borrow_its_mailbox() {
    let slot = WorldRequestSlot::default();
    let captured = slot.clone();
    let mut request = slot.request(move |_| {
        assert!(captured.pending.try_lock().is_some());
        23
    });
    assert!(poll(&mut request).is_pending());
    with_context(|context| assert!(slot.service(context)));
    assert_eq!(poll(&mut request), Poll::Ready(23));
}
