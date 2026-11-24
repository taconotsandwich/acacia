//! Retired playbacks keep no state behind their handles. Tests read the outcome
//! each one reported through its termination event, or the full result from a
//! wait taken before it ended.
#![allow(dead_code)]

use acacia_ecs::{Resource, World};
use acacia_tween::{
    TweenHandle, TweenId, TweenOutcome, TweenResult, TweenTerminated, handle::TweenWait,
};
use std::{
    collections::HashMap,
    future::Future,
    pin::Pin,
    task::{Context, Poll, Waker},
};

#[derive(Default)]
struct Reported(HashMap<TweenId, TweenOutcome>);
impl Resource for Reported {}

/// The outcome `handle` reported. Panics if its playback has not retired.
pub fn reported_outcome(world: &mut World, handle: &TweenHandle) -> TweenOutcome {
    if world.get_resource::<Reported>().is_none() {
        world.insert_resource(Reported::default());
    }
    let mut events = Vec::new();
    {
        let mut queue = world.events().send_queue::<TweenTerminated>();
        events.extend(queue.read().iter().map(|e| (e.tween_id, e.outcome)));
        queue.swap();
        events.extend(queue.read().iter().map(|e| (e.tween_id, e.outcome)));
    }
    let reported = world
        .get_resource_mut::<Reported>()
        .expect("inserted above");
    reported.0.extend(events);
    *reported
        .0
        .get(&handle.id())
        .expect("this playback has not reported an outcome")
}

/// The result a wait resolved to. Panics if its playback has not retired.
pub fn settled(wait: &mut TweenWait) -> TweenResult {
    match Pin::new(wait).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(Some(result)) => result,
        Poll::Ready(None) => panic!("this wait was taken after its playback retired"),
        Poll::Pending => panic!("this playback has not retired"),
    }
}
