//! Which elements a published action reaches: the one it happened at, and the
//! ancestors that asked to hear it.

use crate::test_support::event_delivery::*;
use crate::test_support::event_delivery::{click, element};

use super::*;

#[test]
fn an_action_reaches_only_its_own_element_when_no_ancestor_listens() {
    let (mut world, [_, _, inner]) = nested(["", "", ""]);

    let clicks = click(&mut world, UiEventId::Click);

    let inner_id = element(&world, inner);
    assert_eq!(clicks, [(inner, inner_id, inner_id)]);
}

#[test]
pub(crate) fn a_listening_ancestor_receives_a_copy_naming_where_it_happened() {
    crate::test_support::event_delivery::a_listening_ancestor_receives_a_copy_naming_where_it_happened();
}

#[test]
fn an_ancestor_hears_only_the_events_it_named() {
    let (mut world, [_, _, inner]) = nested([r#"acacia-on="click""#, "", ""]);

    let presses = click(&mut world, UiEventId::Press);

    let inner_id = element(&world, inner);
    assert_eq!(
        presses,
        [(inner, inner_id, inner_id), (inner, inner_id, inner_id)],
        "a press and its release, and neither reaches the click listener"
    );
}

#[test]
fn listeners_are_reached_nearest_first() {
    let (mut world, [outer, middle, inner]) = nested([
        r#"acacia-on="click""#,
        r#"acacia-on="pointerenter pointermove pointerleave click""#,
        "",
    ]);

    let nodes: Vec<_> = click(&mut world, UiEventId::Click)
        .into_iter()
        .map(|(node, ..)| node)
        .collect();

    assert_eq!(nodes, [inner, middle, outer]);
}

#[test]
pub(crate) fn an_element_an_event_stops_at_hears_it_and_ends_the_way_up() {
    crate::test_support::event_delivery::an_element_an_event_stops_at_hears_it_and_ends_the_way_up();
}

#[test]
fn an_event_that_stops_where_it_happened_reaches_no_ancestor() {
    let (mut world, [_, _, inner]) = nested([r#"acacia-on="click""#, "", r#"acacia-on-stop="click""#]);

    let nodes: Vec<_> = click(&mut world, UiEventId::Click)
        .into_iter()
        .map(|(node, ..)| node)
        .collect();

    assert_eq!(nodes, [inner]);
}

#[test]
fn an_ancestor_that_only_stops_an_event_receives_no_copy() {
    let (mut world, [_, _, inner]) = nested([r#"acacia-on="click""#, r#"acacia-on-stop="click""#, ""]);

    let nodes: Vec<_> = click(&mut world, UiEventId::Click)
        .into_iter()
        .map(|(node, ..)| node)
        .collect();

    assert_eq!(nodes, [inner]);
}

#[test]
fn per_phase_listeners_and_stops_match_only_the_named_phase() {
    let (mut world, [outer, _, inner]) = nested([
        r#"acacia-on="pointerdown pointerup""#,
        "",
        r#"acacia-on-stop="pointerdown""#,
    ]);

    let _ = click(&mut world, UiEventId::Press);
    let stream = world.resource::<acacia_events::EngineEventQueue>();
    let press_phases: Vec<_> = stream
        .current_frame_ui_actions()
        .into_iter()
        .filter(|record| record.event.event == UiEventId::Press)
        .map(|record| (record.node, record.event.phase))
        .collect();
    assert_eq!(
        press_phases,
        [
            (inner, UiEventPhase::Start),
            (inner, UiEventPhase::End),
            (outer, UiEventPhase::End),
        ],
        "pointerdown stops at inner while pointerup still reaches outer"
    );
}
