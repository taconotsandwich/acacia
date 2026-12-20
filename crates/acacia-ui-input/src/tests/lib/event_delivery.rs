//! DOM event propagation through code listeners and single-target queue records.

use std::sync::Arc;

use acacia_ui_api::UIDispatchPhase;

use crate::test_support::event_delivery::{Delivered, click, element, listen, nested};

use super::*;

#[test]
fn an_action_reaches_only_its_own_element_when_no_ancestor_listens() {
    let (mut world, [_, _, inner]) = nested();

    let clicks = click(&mut world, UIEventId::Click);

    let inner_id = element(&world, inner);
    assert_eq!(clicks, [(inner, inner_id, inner_id)]);
}

#[test]
pub(crate) fn a_listening_ancestor_receives_a_copy_naming_where_it_happened() {
    crate::test_support::event_delivery::a_listening_ancestor_receives_a_copy_naming_where_it_happened();
}

#[test]
fn an_ancestor_hears_only_the_events_it_named() {
    let (mut world, [outer, _, inner]) = nested();
    let log: Delivered = Arc::default();
    listen(&mut world, outer, "click", false, false, &log);

    let presses = click(&mut world, UIEventId::Press);

    let inner_id = element(&world, inner);
    assert_eq!(
        presses,
        [(inner, inner_id, inner_id), (inner, inner_id, inner_id)],
        "a press and its release, and neither reaches the click listener"
    );
    assert!(log.lock().unwrap().iter().all(|entry| entry.4 == UIEventId::Click));
}

#[test]
fn listeners_are_reached_nearest_first() {
    let (mut world, [outer, middle, inner]) = nested();
    let log: Delivered = Arc::default();
    listen(&mut world, outer, "click", false, false, &log);
    for event_type in ["pointerenter", "pointermove", "pointerleave", "click"] {
        listen(&mut world, middle, event_type, false, false, &log);
    }
    listen(&mut world, inner, "click", false, false, &log);

    let _ = click(&mut world, UIEventId::Click);
    let nodes: Vec<_> = log
        .lock()
        .unwrap()
        .iter()
        .filter(|entry| entry.4 == UIEventId::Click)
        .map(|entry| entry.0)
        .collect();

    assert_eq!(nodes, [inner, middle, outer]);
}

#[test]
pub(crate) fn an_element_an_event_stops_at_hears_it_and_ends_the_way_up() {
    crate::test_support::event_delivery::an_element_an_event_stops_at_hears_it_and_ends_the_way_up();
}

#[test]
fn an_event_that_stops_where_it_happened_reaches_no_ancestor() {
    let (mut world, [outer, _, inner]) = nested();
    let log: Delivered = Arc::default();
    listen(&mut world, outer, "click", false, false, &log);
    listen(&mut world, inner, "click", false, true, &log);

    let _ = click(&mut world, UIEventId::Click);
    let nodes: Vec<_> = log.lock().unwrap().iter().map(|entry| entry.0).collect();

    assert_eq!(nodes, [inner]);
}

#[test]
fn per_phase_listeners_and_stops_match_only_the_named_phase() {
    let (mut world, [outer, _, inner]) = nested();
    let log: Delivered = Arc::default();
    listen(&mut world, outer, "pointerdown", false, false, &log);
    listen(&mut world, outer, "pointerup", false, false, &log);
    listen(&mut world, inner, "pointerdown", false, true, &log);
    listen(&mut world, inner, "pointerup", false, false, &log);

    let _ = click(&mut world, UIEventId::Press);
    let press_phases: Vec<_> = log
        .lock()
        .unwrap()
        .iter()
        .filter(|entry| entry.4 == UIEventId::Press)
        .map(|entry| (entry.0, entry.5))
        .collect();
    assert_eq!(
        press_phases,
        [
            (inner, UIEventPhase::Start),
            (inner, UIEventPhase::End),
            (outer, UIEventPhase::End),
        ],
        "pointerdown stops at inner while pointerup still reaches outer"
    );
}

#[test]
fn non_bubbling_pointerenter_and_pointerleave_do_not_bubble_to_ancestors() {
    let (mut world, [outer, middle, inner]) = nested();
    let log: Delivered = Arc::default();
    for event_type in ["pointerenter", "pointerleave", "pointermove"] {
        listen(&mut world, outer, event_type, false, false, &log);
    }
    for event_type in ["pointerenter", "pointerleave"] {
        listen(&mut world, middle, event_type, true, false, &log);
    }
    listen(&mut world, inner, "pointermove", false, false, &log);

    // Move onto inner -> pointerenter fires directly on each entered ancestor (Target),
    // and middle also captures inner's pointerenter, while outer NEVER gets a Bubble delivery.
    pointer_frame(&mut world, [10.0, 10.0], &[]);
    let enters: Vec<_> = log
        .lock()
        .unwrap()
        .iter()
        .filter(|entry| (entry.4, entry.5) == (UIEventId::Hover, UIEventPhase::Start))
        .map(|entry| (entry.0, entry.3, entry.2))
        .collect();
    let inner_id = element(&world, inner);
    assert!(
        enters
            .iter()
            .all(|&(node, phase, _)| !(node == outer && phase == UIDispatchPhase::Bubble)),
        "pointerenter must not bubble to outer: {enters:?}"
    );
    assert!(
        enters
            .iter()
            .any(|&(node, phase, origin)| node == middle && phase == UIDispatchPhase::Capture && origin == inner_id),
        "pointerenter is still observable in capture phase: {enters:?}"
    );

    // pointermove still bubbles to outer.
    log.lock().unwrap().clear();
    pointer_frame(&mut world, [15.0, 15.0], &[]);
    let moves: Vec<_> = log
        .lock()
        .unwrap()
        .iter()
        .filter(|entry| (entry.4, entry.5) == (UIEventId::Hover, UIEventPhase::Update))
        .map(|entry| (entry.0, entry.3))
        .collect();
    assert_eq!(
        moves,
        [(inner, UIDispatchPhase::Target), (outer, UIDispatchPhase::Bubble)]
    );
}
