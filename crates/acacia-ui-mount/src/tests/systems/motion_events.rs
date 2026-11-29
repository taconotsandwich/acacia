//! Transition and animation events: what an element that listens is told
//! about a movement, and that an element no one listens to publishes nothing.

use super::*;

#[test]
fn a_listening_element_hears_its_transition_begin_after_the_delay_and_end() {
    let (mut world, entity, [_, boxed, _]) = moving("", r#"data-on="transition""#);
    state(&mut world, entity).write_class_at(boxed, "dim", true);

    assert_eq!(frame(&mut world, 0.1), [], "the change waits out its delay");
    assert_eq!(
        frame(&mut world, 0.6),
        [(boxed, UiEventId::Transition, UiEventPhase::Start, opacity())]
    );
    assert_eq!(frame(&mut world, 0.5), [], "still moving");
    assert_eq!(
        frame(&mut world, 0.6),
        [(boxed, UiEventId::Transition, UiEventPhase::End, opacity())]
    );
    assert_eq!(
        frame(&mut world, 1.0),
        [],
        "an ended movement says nothing more"
    );
}

#[test]
fn an_element_no_one_listens_to_publishes_no_movement_events() {
    let (mut world, entity, [_, boxed, spin]) = moving(r#"data-on="click""#, "");
    let mounted = state(&mut world, entity);
    mounted.write_class_at(boxed, "dim", true);
    mounted.write_class_at(spin, "on", true);

    for _ in 0..8 {
        assert_eq!(frame(&mut world, 0.3), []);
        assert!(
            state(&mut world, entity).motion_events.is_empty(),
            "nothing is queued for an element no one hears"
        );
    }
}

#[test]
fn a_listening_ancestor_hears_the_movement_of_an_element_below_it() {
    let (mut world, entity, [outer, boxed, _]) = moving(r#"data-on="transition""#, "");
    state(&mut world, entity).write_class_at(boxed, "dim", true);

    frame(&mut world, 0.1);
    assert_eq!(
        frame(&mut world, 0.6),
        [
            (boxed, UiEventId::Transition, UiEventPhase::Start, opacity()),
            (outer, UiEventId::Transition, UiEventPhase::Start, opacity()),
        ],
        "the element it happened at receives it, and the ancestor a copy"
    );
}

#[test]
fn an_element_that_ends_the_way_up_keeps_its_movement_from_the_ancestor() {
    let (mut world, entity, [_, boxed, _]) =
        moving(r#"data-on="transition""#, r#"data-on-stop="transition""#);
    state(&mut world, entity).write_class_at(boxed, "dim", true);

    for _ in 0..8 {
        assert_eq!(frame(&mut world, 0.3), []);
    }
}

#[test]
fn a_movement_replaced_part_way_is_cancelled_and_the_new_one_begins() {
    let (mut world, entity, [_, boxed, _]) = moving("", r#"data-on="transition""#);
    state(&mut world, entity).write_class_at(boxed, "dim", true);
    frame(&mut world, 0.1);
    frame(&mut world, 0.6);

    let mounted = state(&mut world, entity);
    mounted.write_class_at(boxed, "dim", false);
    mounted.write_class_at(boxed, "faint", true);
    assert_eq!(
        frame(&mut world, 0.1),
        [(
            boxed,
            UiEventId::Transition,
            UiEventPhase::Cancel,
            opacity()
        )]
    );
    assert_eq!(
        frame(&mut world, 0.6),
        [(boxed, UiEventId::Transition, UiEventPhase::Start, opacity())]
    );
}

#[test]
fn a_property_under_an_immediate_style_says_nothing_about_its_movement() {
    let (mut world, entity, [_, boxed, _]) = moving("", r#"data-on="transition""#);
    state(&mut world, entity).write_class_at(boxed, "dim", true);
    frame(&mut world, 0.1);
    assert_eq!(frame(&mut world, 0.6).len(), 1, "the movement began");

    hold_opacity(&mut world, entity, boxed, 0.8);
    for _ in 0..6 {
        assert_eq!(frame(&mut world, 0.3), []);
    }
    assert!(
        state(&mut world, entity).transitions.is_empty(),
        "the movement retired without a word"
    );
}

#[test]
fn a_listening_element_hears_its_animation_begin_and_end_by_name() {
    let (mut world, entity, [_, _, spin]) = moving("", r#"data-on="animation""#);
    state(&mut world, entity).write_class_at(spin, "on", true);

    assert_eq!(frame(&mut world, 0.1), [], "the run waits out its delay");
    assert_eq!(
        frame(&mut world, 0.6),
        [(spin, UiEventId::Animation, UiEventPhase::Start, fade())]
    );
    assert_eq!(frame(&mut world, 0.5), []);
    assert_eq!(
        frame(&mut world, 0.6),
        [(spin, UiEventId::Animation, UiEventPhase::End, fade())]
    );
    assert_eq!(frame(&mut world, 1.0), []);
}

#[test]
fn an_animation_stopped_part_way_is_cancelled() {
    let (mut world, entity, [_, _, spin]) = moving("", r#"data-on="animation""#);
    state(&mut world, entity).write_class_at(spin, "on", true);
    frame(&mut world, 0.1);
    frame(&mut world, 0.6);

    state(&mut world, entity).write_class_at(spin, "on", false);
    assert_eq!(
        frame(&mut world, 0.1),
        [(spin, UiEventId::Animation, UiEventPhase::Cancel, fade())]
    );
    assert_eq!(frame(&mut world, 1.0), []);
}

#[test]
fn an_animation_stopped_before_it_began_says_nothing() {
    let (mut world, entity, [_, _, spin]) = moving("", r#"data-on="animation""#);
    state(&mut world, entity).write_class_at(spin, "on", true);
    frame(&mut world, 0.1);

    state(&mut world, entity).write_class_at(spin, "on", false);
    for _ in 0..4 {
        assert_eq!(frame(&mut world, 0.3), []);
    }
}

#[test]
fn an_animation_whose_every_property_is_immediate_says_nothing() {
    let (mut world, entity, [_, _, spin]) = moving("", r#"data-on="animation""#);
    state(&mut world, entity).write_class_at(spin, "on", true);
    frame(&mut world, 0.1);

    hold_opacity(&mut world, entity, spin, 0.8);
    assert_eq!(frame(&mut world, 0.6), [], "its start is not reported");
    state(&mut world, entity).write_class_at(spin, "on", false);
    assert_eq!(
        frame(&mut world, 0.1),
        [],
        "nor is stopping it a cancellation"
    );
}

#[test]
fn an_animation_held_past_its_delay_starts_on_the_frame_it_is_let_go() {
    let (mut world, entity, [_, _, spin]) = moving("", r#"data-on="animation""#);
    state(&mut world, entity).write_class_at(spin, "on", true);
    frame(&mut world, 0.1);
    hold_opacity(&mut world, entity, spin, 0.8);
    assert_eq!(frame(&mut world, 0.6), [], "held past its delay");

    let opacity = acacia_ui_style::longhand_id("opacity").expect("a canonical longhand");
    state(&mut world, entity)
        .clear_style_at(spin, opacity)
        .expect("opacity is a longhand");
    assert_eq!(
        frame(&mut world, 0.1),
        [(spin, UiEventId::Animation, UiEventPhase::Start, fade())],
        "it starts for a listener once a value of it shows"
    );
    assert_eq!(
        frame(&mut world, 0.8),
        [(spin, UiEventId::Animation, UiEventPhase::End, fade())]
    );
}

use crate::test_support::systems::motion_events::{
    fade, frame, hold_opacity, moving, opacity, state,
};
