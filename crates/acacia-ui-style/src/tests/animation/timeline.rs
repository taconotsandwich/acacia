use crate::animation::sample;
use crate::computed::ComputedStyle;
use crate::longhand_id;
use crate::property::registry::UiDamage;
use crate::property::{StepPosition, Steps};

use super::*;

/// The identifier of one canonical longhand, by CSS name.
fn animated(css_name: &str) -> UiPropertyId {
    longhand_id(css_name).expect("test names a canonical longhand")
}

/// A key at `offset` holding `value`, paced by whatever the animation says.
fn key(offset: f32, value: f32) -> Keyframe {
    Keyframe {
        offset,
        value: AnimatableValue::Float(value),
        timing: None,
    }
}

/// An opacity track that rises and then falls part way back, so that a run
/// read backwards is not the same as a run read forwards.
fn dimming() -> Track {
    Track::new(
        animated("opacity"),
        vec![key(0.0, 0.0), key(0.5, 1.0), key(1.0, 0.25)],
    )
    .expect("a track with keys")
}

/// A one-second linear animation of `track`, run once.
fn animation(track: Track) -> Timeline {
    let mut timeline = Timeline::new(vec![track], 1.0);
    timeline.timing = TimingFunction::Linear;
    timeline
}

/// The opacity `timeline` writes `elapsed_secs` after it started, or `None`
/// when it writes nothing at all then.
///
/// Every value an animation produces is read this way: through the segments it
/// hands out and the one sampler that writes them.
fn opacity_at(timeline: &Timeline, elapsed_secs: f32) -> Option<f32> {
    let mut style = ComputedStyle::default();
    let mut written = false;
    for (segment, segment_elapsed_secs) in timeline.segments_at(elapsed_secs) {
        sample(&mut style, &segment, segment_elapsed_secs);
        written = true;
    }
    written.then_some(style.opacity)
}

#[test]
fn keys_are_kept_in_offset_order_however_they_were_written() {
    let track = Track::new(
        animated("opacity"),
        vec![key(1.0, 0.25), key(0.0, 0.0), key(0.5, 1.0)],
    )
    .expect("a track with keys");
    let offsets: Vec<f32> = track.keys().iter().map(|key| key.offset).collect();
    assert_eq!(offsets, [0.0, 0.5, 1.0]);
}

#[test]
fn a_track_with_no_keys_is_not_a_track() {
    assert!(Track::new(animated("opacity"), Vec::new()).is_none());
}

#[test]
fn a_run_moves_from_one_key_to_the_next() {
    let timeline = animation(dimming());
    assert_eq!(opacity_at(&timeline, 0.0), Some(0.0));
    assert_eq!(opacity_at(&timeline, 0.25), Some(0.5));
    assert_eq!(opacity_at(&timeline, 0.5), Some(1.0));
    assert_eq!(opacity_at(&timeline, 0.75), Some(0.625));
}

#[test]
fn a_track_holds_the_nearest_key_outside_the_ones_it_has() {
    let timeline = animation(
        Track::new(animated("opacity"), vec![key(0.25, 0.25), key(0.75, 0.75)])
            .expect("a track with keys"),
    );
    assert_eq!(
        opacity_at(&timeline, 0.0),
        Some(0.25),
        "before its first key a track holds that key"
    );
    assert_eq!(opacity_at(&timeline, 0.5), Some(0.5));
    assert_eq!(
        opacity_at(&timeline, 0.9),
        Some(0.75),
        "after its last key a track holds that key"
    );
}

#[test]
fn a_key_paces_the_movement_that_leaves_it() {
    let mut keys = vec![key(0.0, 0.0), key(0.5, 1.0), key(1.0, 0.0)];
    keys[0].timing = Some(TimingFunction::Steps(Steps {
        count: 2,
        position: StepPosition::JumpEnd,
    }));
    let timeline = animation(Track::new(animated("opacity"), keys).expect("a track with keys"));
    assert_eq!(
        opacity_at(&timeline, 0.1),
        Some(0.0),
        "a stepped key has not moved before its first jump"
    );
    assert_eq!(opacity_at(&timeline, 0.3), Some(0.5), "one jump of two");
    assert_eq!(
        opacity_at(&timeline, 0.75),
        Some(0.5),
        "the key after it states no pacing, so the animation's linear applies"
    );
}

#[test]
fn an_animation_writes_nothing_while_it_waits() {
    let mut timeline = animation(dimming());
    timeline.delay_secs = 0.5;
    assert_eq!(timeline.progress_at(0.25), None);
    assert_eq!(opacity_at(&timeline, 0.25), None);
    assert_eq!(opacity_at(&timeline, 0.5), Some(0.0), "and starts on time");
}

#[test]
fn a_backwards_fill_holds_the_opening_values_while_it_waits() {
    let mut timeline = animation(dimming());
    timeline.delay_secs = 0.5;
    timeline.fill = FillMode::Backwards;
    assert_eq!(opacity_at(&timeline, 0.0), Some(0.0));
    assert_eq!(opacity_at(&timeline, 0.25), Some(0.0));
}

#[test]
fn an_animation_writes_nothing_once_it_is_over() {
    let timeline = animation(dimming());
    assert_eq!(timeline.progress_at(1.5), None);
    assert_eq!(opacity_at(&timeline, 1.5), None);
    assert!(!timeline.running_at(1.0), "a run is over when its time is");
}

#[test]
fn a_forwards_fill_keeps_the_final_values() {
    let mut timeline = animation(dimming());
    timeline.fill = FillMode::Forwards;
    assert_eq!(opacity_at(&timeline, 1.5), Some(0.25));
    assert!(
        !timeline.running_at(1.5),
        "an animation that is filling is not still running"
    );
}

#[test]
fn every_run_starts_the_keys_again() {
    let mut timeline = animation(dimming());
    timeline.iteration_count = IterationCount::Finite(2.0);
    assert_eq!(opacity_at(&timeline, 0.25), Some(0.5));
    assert_eq!(opacity_at(&timeline, 1.25), Some(0.5), "the second run");
    assert!(timeline.running_at(1.5));
    assert_eq!(opacity_at(&timeline, 2.5), None);
}

#[test]
fn a_fractional_count_stops_part_way_through_its_last_run() {
    let mut timeline = animation(dimming());
    timeline.iteration_count = IterationCount::Finite(2.5);
    timeline.fill = FillMode::Forwards;
    assert!(timeline.running_at(2.25));
    assert_eq!(opacity_at(&timeline, 2.25), Some(0.5));
    assert_eq!(
        opacity_at(&timeline, 3.0),
        Some(1.0),
        "and holds where it stopped rather than where a whole run would end"
    );
}

#[test]
fn an_endless_animation_is_never_over() {
    let mut timeline = animation(dimming());
    timeline.iteration_count = IterationCount::Infinite;
    assert!(timeline.running_at(1_000.0));
    assert_eq!(opacity_at(&timeline, 1_000.25), Some(0.5));
}

#[test]
fn reverse_plays_every_run_from_the_last_key() {
    let mut timeline = animation(dimming());
    timeline.direction = PlaybackDirection::Reverse;
    assert_eq!(opacity_at(&timeline, 0.0), Some(0.25));
    assert_eq!(opacity_at(&timeline, 0.5), Some(1.0));
    assert_eq!(opacity_at(&timeline, 0.75), Some(0.5));
}

#[test]
fn alternate_turns_every_other_run_around() {
    let mut timeline = animation(dimming());
    timeline.iteration_count = IterationCount::Finite(2.0);
    timeline.direction = PlaybackDirection::Alternate;
    assert_eq!(opacity_at(&timeline, 0.25), Some(0.5), "the first run");
    assert_eq!(
        opacity_at(&timeline, 1.25),
        Some(0.625),
        "the second run plays backwards"
    );
}

#[test]
fn alternate_reverse_starts_from_the_other_end() {
    let mut timeline = animation(dimming());
    timeline.iteration_count = IterationCount::Finite(2.0);
    timeline.direction = PlaybackDirection::AlternateReverse;
    assert_eq!(opacity_at(&timeline, 0.25), Some(0.625));
    assert_eq!(opacity_at(&timeline, 1.25), Some(0.5));
}

#[test]
fn an_animation_with_no_duration_is_over_before_it_is_read() {
    let mut timeline = animation(dimming());
    timeline.duration_secs = 0.0;
    timeline.fill = FillMode::Forwards;
    assert!(!timeline.running_at(0.0));
    assert_eq!(
        opacity_at(&timeline, 0.0),
        Some(0.25),
        "which leaves it holding the end of its last run"
    );
}

#[test]
fn what_a_timeline_writes_costs_what_the_property_registry_says() {
    let timeline = animation(dimming());
    let mut style = ComputedStyle::default();
    let costs: Vec<UiDamage> = timeline
        .segments_at(0.25)
        .map(|(segment, elapsed_secs)| sample(&mut style, &segment, elapsed_secs).damage)
        .collect();
    assert_eq!(
        costs,
        [UiDamage::NONE],
        "a promoted property costs nothing while the compositor carries it"
    );
    assert_eq!(style.opacity, 0.5);
}

#[test]
fn a_timeline_without_positive_runs_ends_at_its_start() {
    let mut timeline = animation(dimming());
    for count in [0.0, -0.0, -1.0, f32::NEG_INFINITY, f32::NAN] {
        timeline.iteration_count = IterationCount::Finite(count);
        assert_eq!(timeline.last_run(), (0.0, 0.0), "count {count}");
    }
    timeline.iteration_count = IterationCount::Infinite;
    assert_eq!(timeline.last_run(), (0.0, 1.0));
}
