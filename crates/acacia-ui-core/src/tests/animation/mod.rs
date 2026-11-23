use acacia_ui_style::AnimatableValue;
use acacia_ui_style::animation::timeline::{Keyframe, Track};
use acacia_ui_style::property::IterationCount;

use super::*;

/// A one-second animation of one opacity track, which is enough of a timeline
/// for questions about the clock it is read against.
fn mounted(start_time_secs: f64) -> AnimationState {
    let property = acacia_ui_style::longhand_id("opacity").expect("a canonical longhand");
    let keys = vec![
        Keyframe {
            offset: 0.0,
            value: AnimatableValue::Float(0.0),
            timing: None,
        },
        Keyframe {
            offset: 1.0,
            value: AnimatableValue::Float(1.0),
            timing: None,
        },
    ];
    let track = Track::new(property, keys).expect("a track with keys");
    AnimationState::new("fade", Timeline::new(vec![track], 1.0), start_time_secs)
}

#[test]
fn a_mounted_animation_counts_from_when_it_was_started() {
    let animation = mounted(10.0);
    assert_eq!(animation.play_state(), PlayState::Running);
    assert_eq!(animation.elapsed(10.0), 0.0);
    assert_eq!(animation.elapsed(10.25), 0.25);
}

#[test]
fn pausing_stops_the_clock_where_it_stood() {
    let mut animation = mounted(10.0);
    animation.set_play_state(PlayState::Paused, 10.25);
    assert_eq!(animation.play_state(), PlayState::Paused);
    assert_eq!(animation.elapsed(10.25), 0.25);
    assert_eq!(
        animation.elapsed(11.0),
        0.25,
        "a paused animation is not somewhere else a moment later"
    );
}

#[test]
fn resuming_carries_on_from_where_it_stopped() {
    let mut animation = mounted(10.0);
    animation.set_play_state(PlayState::Paused, 10.25);
    animation.set_play_state(PlayState::Running, 11.0);
    assert_eq!(animation.play_state(), PlayState::Running);
    assert_eq!(
        animation.elapsed(11.0),
        0.25,
        "the pause is not time the animation spent running"
    );
    assert_eq!(animation.elapsed(11.5), 0.75);
}

#[test]
fn pausing_what_is_already_paused_leaves_its_place_alone() {
    let mut animation = mounted(10.0);
    animation.set_play_state(PlayState::Paused, 10.25);
    animation.set_play_state(PlayState::Paused, 11.0);
    assert_eq!(animation.elapsed(11.0), 0.25);
    animation.set_play_state(PlayState::Running, 11.0);
    assert_eq!(animation.elapsed(11.0), 0.25);
}

#[test]
fn a_delayed_animation_has_not_started_when_it_is_mounted() {
    let mut animation = mounted(10.0);
    animation.timeline.delay_secs = 0.5;
    assert!(
        animation.timeline.running_at(animation.elapsed(10.0)),
        "an animation waiting out its delay has everything still to run"
    );
    assert_eq!(
        animation.timeline.progress_at(animation.elapsed(10.25)),
        None
    );
    assert_eq!(
        animation.timeline.progress_at(animation.elapsed(10.75)),
        Some(0.25)
    );
}

#[test]
fn an_animation_holds_the_values_the_cascade_gave_what_it_moves() {
    let base = ComputedStyle {
        opacity: 0.4,
        ..Default::default()
    };
    let mut animation = mounted(10.0).against(&base);

    let mut style = ComputedStyle {
        opacity: 1.0,
        ..Default::default()
    };
    animation.restore(&mut style);
    assert_eq!(
        style.opacity, 0.4,
        "what shows through is what the cascade said, not what a frame wrote"
    );

    animation.timeline.tracks = Vec::new().into();
    let unmoved = animation.against(&base);
    let mut style = ComputedStyle::default();
    unmoved.restore(&mut style);
    assert_eq!(
        style.opacity,
        ComputedStyle::default().opacity,
        "an animation that moves nothing holds nothing back"
    );
}

/// The edges a frame at `time_secs` crosses, as a list.
fn crossing(animation: &mut AnimationState, time_secs: f64) -> Vec<UiEventPhase> {
    animation.crossed(time_secs).collect()
}

#[test]
fn an_animation_starts_after_its_delay_and_ends_after_its_last_run() {
    let mut animation = mounted(10.0);
    animation.timeline.delay_secs = 0.5;
    assert_eq!(crossing(&mut animation, 10.25), [], "still waiting");
    assert!(!animation.underway());
    assert_eq!(crossing(&mut animation, 10.75), [UiEventPhase::Start]);
    assert!(animation.underway());
    assert_eq!(crossing(&mut animation, 11.0), [], "it started once");
    assert_eq!(crossing(&mut animation, 11.5), [UiEventPhase::End]);
    assert!(!animation.underway());
    assert_eq!(crossing(&mut animation, 12.0), [], "it ended once");
}

#[test]
fn one_frame_can_cross_both_edges() {
    let mut animation = mounted(10.0);
    assert_eq!(
        crossing(&mut animation, 12.0),
        [UiEventPhase::Start, UiEventPhase::End],
        "a frame that first sees the animation after its last run sees all of it"
    );
}

#[test]
fn a_paused_clock_crosses_nothing() {
    let mut animation = mounted(10.0);
    animation.timeline.delay_secs = 0.5;
    animation.set_play_state(PlayState::Paused, 10.25);
    assert_eq!(crossing(&mut animation, 12.0), []);
    animation.set_play_state(PlayState::Running, 12.0);
    assert_eq!(crossing(&mut animation, 12.5), [UiEventPhase::Start]);
}

#[test]
fn an_animation_that_runs_forever_never_ends() {
    let mut animation = mounted(10.0);
    animation.timeline.iteration_count = IterationCount::Infinite;
    assert_eq!(crossing(&mut animation, 10.0), [UiEventPhase::Start]);
    assert_eq!(crossing(&mut animation, 1000.0), []);
    assert!(animation.underway());
}
